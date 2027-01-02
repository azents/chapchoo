import {
  AgentTaskPage,
  WorkSessionLiveApprovals,
} from "@chapchoo/rpc-client/wire/computers";
import { expect, test } from "@playwright/test";
import superjson from "superjson";
import { installChatChanges, notifyChatChange } from "./chatChangeFixture";
import { containerInput, containerUser } from "./chatContainerFixture";
import type {
  ChatProgress,
  ConversationHeader,
  ConversationRecord,
} from "@chapchoo/web-core/conversation-types";

test("current execution controls thinking across idle, attention, read failure and recovery", async ({
  page,
}) => {
  let foreground: ConversationHeader["foreground"] = "idle";
  let failed = false;
  let activityReads = 0;
  let requests: ConversationRecord[] = [];
  let progress: ChatProgress | null = null;
  let waitingForInput = false;
  const unexpected: string[] = [];
  await page.route("**/api/trpc/**", async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    let value: unknown;
    switch (method) {
      case "auth.identity":
        value = containerUser;
        break;
      case "computers.get":
        if (containerInput.initial.type !== "detail") {
          throw new Error("Missing Agent fixture");
        }
        value = containerInput.initial.agent;
        break;
      case "conversations.activity":
        activityReads += 1;
        if (failed) {
          await route.fulfill({
            status: 500,
            json: {
              error: {
                json: {
                  message: "Activity unavailable",
                  code: -32603,
                  data: {
                    code: "INTERNAL_SERVER_ERROR",
                    path: method,
                    reason: null,
                    httpStatus: 500,
                  },
                },
              },
            },
          });
          return;
        }
        value = {
          ...containerInput.initialConversation,
          header: {
            ...containerInput.initialConversation.header,
            foreground,
            progress: progress ?? void 0,
            waitingForInput,
          },
          records: requests,
        };
        break;
      case "conversations.messages":
        value = containerInput.initialMessages;
        break;
      case "conversations.notificationState":
        value = { agents: [], unreadTotal: 0 };
        break;
      case "conversations.model":
        value = {};
        break;
      case "computers.tasks.command": {
        const { json } = route.request().postDataJSON() as {
          json: { operation: string };
        };
        if (json.operation === "work_approvals") {
          value = Array.from(
            WorkSessionLiveApprovals.encode(
              WorkSessionLiveApprovals.create(),
            ).finish(),
          );
        } else {
          expect(json.operation).toBe("list");
          value = Array.from(
            AgentTaskPage.encode({ tasks: [], attention: 0 }).finish(),
          );
        }
        break;
      }
      default:
        unexpected.push(method ?? route.request().url());
        await route.abort();
        return;
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(value) } },
    });
  });
  await installChatChanges(page);
  await page.goto(
    "/iframe.html?id=chat-container-transport--enqueue-failure&viewMode=story",
  );
  const thinking = page
    .getByRole("log")
    .getByRole("status")
    .filter({ hasText: "Thinking" });
  const usingComputer = page.getByRole("button", { name: /Using computer/ });
  await expect.poll(() => activityReads).toBeGreaterThan(0);
  await expect(thinking).toHaveCount(0);
  foreground = "working";
  progress = { kind: "computer" };
  await notifyChatChange(page);
  await expect(thinking).toBeVisible();
  await expect(usingComputer).toBeVisible();
  await expect(page.locator("[data-message-id]")).toHaveCount(0);
  for (const next of ["requiresAction", "idle"] as const) {
    foreground = next;
    await notifyChatChange(page);
    await expect(thinking).toHaveCount(0);
    foreground = "working";
    await notifyChatChange(page);
    await expect(thinking).toBeVisible();
  }
  requests = [
    {
      key: "request:approval",
      nativeId: "approval",
      kind: "request",
      anchor: { ordinal: 1n, index: 0n },
      updatedOrdinal: 1n,
      content: [],
      locations: [],
      responder: { token: "fixture-only" },
      question: {
        type: "permission",
        title: "Approve this work",
        content: [],
        locations: [],
        options: [{ id: "allow", title: "Allow", scope: "once" }],
      },
    },
  ];
  await notifyChatChange(page);
  await expect(
    page.getByRole("region", { name: "Approve this work" }),
  ).toBeVisible();
  await expect(thinking).toHaveCount(0);
  await expect(usingComputer).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: /Waiting for your answer/ }),
  ).toBeVisible();
  requests = [];
  await notifyChatChange(page);
  await expect(thinking).toBeVisible();
  await expect(usingComputer).toBeVisible();
  waitingForInput = true;
  await notifyChatChange(page);
  await expect(usingComputer).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: /Waiting for your answer/ }),
  ).toBeVisible();
  waitingForInput = false;
  progress = { kind: "thinking" };
  await notifyChatChange(page);
  await expect(page.getByRole("button", { name: /Thinking/ })).toBeVisible();
  failed = true;
  await notifyChatChange(page);
  await expect(thinking).toHaveCount(0);
  await expect(page.getByRole("button", { name: /Thinking/ })).toHaveCount(0);
  failed = false;
  await notifyChatChange(page);
  await expect(thinking).toBeVisible();
  expect(unexpected).toEqual([]);
});
