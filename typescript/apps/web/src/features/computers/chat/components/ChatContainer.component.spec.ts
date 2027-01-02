import * as tasks from "@chapchoo/rpc-client/wire/computers";
import { InputAttemptDisposition } from "@chapchoo/rpc-client/wire/conversations";
import { expect, test } from "@playwright/test";
import superjson from "superjson";
import { installChatChanges, notifyChatChange } from "./chatChangeFixture";
import {
  attachmentContainerInput,
  containerFailure,
  containerInput,
  containerUser,
  deferredContainerInput,
  firstAttachmentContainerInput,
} from "./chatContainerFixture";
import type { Route } from "@playwright/test";

test.use({ timezoneId: containerUser.display.timeZone });

const chatRpc =
  /\/api\/trpc\/(?!(?:computers\.tasks\.command|conversations\.notificationState)(?:\?|$))/;
const taskRpc = "**/api/trpc/computers.tasks.command";

test.beforeEach(async ({ page }) => {
  await page.route(
    /\/api\/trpc\/conversations\.notificationState(?:\?|$)/,
    (route) =>
      route.fulfill({
        json: {
          result: { data: superjson.serialize({ agents: [], unreadTotal: 0 }) },
        },
      }),
  );
  await page.route(taskRpc, async (route) => {
    const { json } = route.request().postDataJSON() as {
      json: { operation: string };
    };
    if (json.operation === "work_approvals") {
      return taskResponse(
        route,
        tasks.WorkSessionLiveApprovals.encode(
          tasks.WorkSessionLiveApprovals.create(),
        ).finish(),
      );
    }
    if (json.operation === "work_get_limit") {
      return taskResponse(
        route,
        tasks.WorkSessionLimitStatus.encode(
          tasks.WorkSessionLimitStatus.create(),
        ).finish(),
      );
    }
    expect(json.operation).toBe("list");
    await taskResponse(
      route,
      tasks.AgentTaskPage.encode({ tasks: [], attention: 0 }).finish(),
    );
  });
});

async function taskResponse(route: Route, value: Uint8Array): Promise<void> {
  await route.fulfill({
    json: { result: { data: superjson.serialize(Array.from(value)) } },
  });
}

for (const first of [false, true]) {
  test(`Chat selects files, uploads once in order, and recovers the ${first ? "first" : "existing"} conversation Send`, async ({
    page,
  }) => {
    await installChatChanges(page);
    if (first) {
      await page.setViewportSize({ width: 390, height: 844 });
    }
    const input = first
      ? firstAttachmentContainerInput
      : attachmentContainerInput;
    const selected: string[] = [];
    const originals: string[] = [];
    let retainedPreview = false;
    let submitted: unknown;
    let requestId: string | null = null;
    let admitted = false;
    let sends = 0;
    const secondUpload = Promise.withResolvers<void>();
    const sendResponse = Promise.withResolvers<void>();
    await page.route("**/api/chat-attachments/upload?**", async (route) => {
      const url = new URL(route.request().url());
      const name = url.searchParams.get("displayName") ?? "";
      expect(route.request().method()).toBe("POST");
      expect(url.searchParams.get("conversationId")).toBe(
        first && selected.length === 0 ? null : "conversation",
      );
      if (name === "oversized.bin") {
        await route.fulfill({
          status: 413,
          json: { reason: "DOMAIN_REASON_ATTACHMENT_FILE_BYTES" },
        });
        return;
      }
      selected.push(name);
      expect(route.request().postDataBuffer()?.toString()).toBe(
        name.split(".")[0],
      );
      if (selected.length === 2) {
        await secondUpload.promise;
      }
      await route.fulfill({
        status: 201,
        json: {
          uploadId: `uploaded-${selected.length}`,
          conversationId: "conversation",
        },
      });
    });
    await page.route("**/api/chat-attachments/preview?**", async (route) => {
      const query = new URL(route.request().url()).searchParams;
      expect(Object.fromEntries(query)).toEqual({
        agentId: "agent",
        conversationId: "conversation",
        inputId: "retained-input",
        attachmentId: "retained-file",
      });
      await route.fulfill({
        status: 200,
        contentType: "image/png",
        body: Buffer.from(
          "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+W1gAAAABJRU5ErkJggg==",
          "base64",
        ),
      });
      retainedPreview = true;
    });
    await page.route("**/api/chat-attachments/original?**", async (route) => {
      const method = route.request().method();
      originals.push(method);
      await route.fulfill({
        status: 200,
        contentType: "application/octet-stream",
        headers: { "Content-Disposition": 'attachment; filename="report.bin"' },
        body: method === "HEAD" ? "" : "fixture bytes",
      });
    });
    await page.route(chatRpc, async (route) => {
      const method = new URL(route.request().url()).pathname.split("/").at(-1);
      let value: unknown;
      switch (method) {
        case "auth.identity":
          value = containerUser;
          break;
        case "computers.get":
          if (input.initial.type !== "detail") {
            throw new Error("Fixture requires Agent detail");
          }
          value = input.initial.agent;
          break;
        case "conversations.region":
        case "conversations.activity":
          value = input.initialConversation;
          break;
        case "conversations.messages":
          value = input.initialMessages;
          break;
        case "conversations.model":
          value = {};
          break;
        case "conversations.send":
          sends++;
          submitted = route.request().postDataJSON();
          requestId = (submitted as { json: { requestId: string } }).json
            .requestId;
          await sendResponse.promise;
          await route.abort("failed");
          return;
        case "conversations.readInputAttempt":
          expect(route.request().postDataJSON()).toMatchObject({
            json: {
              requestId,
              agentId: "agent",
              conversationId: "conversation",
            },
          });
          value = {
            disposition: admitted ? 1 : 0,
            failure: 0,
            results: [],
            acceptance: admitted
              ? { id: "submitted", requestId, conversationId: "conversation" }
              : null,
          };
          break;
        default:
          throw new Error(
            `Unexpected attachment fixture request: ${method ?? "missing"}`,
          );
      }
      await route.fulfill({
        json: { result: { data: superjson.serialize(value) } },
      });
    });
    await page.goto(
      `/iframe.html?id=chat-container-transport--${first ? "first-attachments" : "attachments"}&viewMode=story`,
    );
    if (!first) {
      await page
        .getByRole("button", { name: "waiting.gif", exact: true })
        .click();
      const pending = page.getByRole("dialog", { name: "Attachments" });
      await expect(pending).toBeVisible();
      await expect.poll(() => retainedPreview).toBe(true);
      await expect(
        pending.getByRole("button", { name: "Open original" }),
      ).toHaveCount(0);
      expect(originals).toEqual([]);
      await page.keyboard.press("Escape");
      await page
        .getByRole("button", { name: "report.bin", exact: true })
        .click();
      const download = page.getByRole("link", {
        name: "Download",
        exact: true,
      });
      await expect(download).toBeVisible();
      expect(originals).toEqual(["HEAD"]);
      const downloaded = page.waitForEvent("download");
      await download.click();
      expect((await downloaded).suggestedFilename()).toBe("report.bin");
      expect(originals).toEqual(["HEAD", "GET"]);
      await page.keyboard.press("Escape");
    }
    const attach = page.getByRole("button", {
      name: "Attach files",
      exact: true,
    });
    const send = page.getByRole("button", { name: "Send", exact: true });
    const editor = page.getByRole("textbox", { name: "Message", exact: true });
    await expect(attach).toHaveText("");
    await expect(attach.locator("svg")).toBeVisible();
    const [attachBox, sendBox, editorBox] = await Promise.all([
      attach.boundingBox(),
      (first
        ? send
        : page.getByRole("button", {
            name: "Start voice conversation",
            exact: true,
          })
      ).boundingBox(),
      editor.boundingBox(),
    ]);
    if (!attachBox || !sendBox || !editorBox) {
      throw new Error("The actions and editor must have visible bounds");
    }
    expect(Math.abs(attachBox.x - editorBox.x)).toBeLessThan(
      attachBox.width / 2,
    );
    expect(attachBox.x + attachBox.width).toBeLessThan(sendBox.x);
    expect(
      Math.abs(
        attachBox.y + attachBox.height / 2 - (sendBox.y + sendBox.height / 2),
      ),
    ).toBeLessThan(2);
    const chooser = page.waitForEvent("filechooser");
    if (first) {
      await attach.click();
    } else {
      await attach.press("Enter");
    }
    await (
      await chooser
    ).setFiles([
      {
        name: "first.bin",
        mimeType: "application/octet-stream",
        buffer: Buffer.from("first"),
      },
      ...(first
        ? [
            {
              name: "oversized.bin",
              mimeType: "application/octet-stream",
              buffer: Buffer.from("oversized"),
            },
          ]
        : []),
      {
        name: "second.bin",
        mimeType: "application/octet-stream",
        buffer: Buffer.from("second"),
      },
    ]);
    await expect(page.getByText("first.bin", { exact: true })).toBeVisible();
    await editor.fill("Use both files");
    try {
      await expect(
        page.getByText(`Uploading attachments · 1 / ${first ? 3 : 2}`),
      ).toBeVisible();
      expect(submitted).toBeUndefined();
      await expect(send).toBeDisabled();
      await expect(editor).toHaveText("Use both files");
      await expect(page.locator('[data-input-state="sending"]')).toHaveCount(0);
    } finally {
      secondUpload.resolve();
    }
    try {
      if (first) {
        const failed = page.getByRole("button", {
          name: "Remove oversized.bin",
        });
        await expect(failed).toBeEnabled();
        await expect(send).toBeDisabled();
        await expect(page.getByRole("alert")).toContainText("oversized.bin");
        await failed.click();
      }
      await expect(send).toBeEnabled();
      expect(sends).toBe(0);
      await send.click();
      const bubble = page
        .getByRole("log")
        .locator('[data-input-state="sending"] [data-user-bubble]');
      await expect(bubble).toContainText("Use both files");
      await expect(bubble).toContainText("second.bin");
      await expect(bubble).toHaveCSS("opacity", "0.6");
      await expect(editor).toHaveText("");
      await expect
        .poll(() => submitted)
        .toMatchObject({
          json: {
            conversationId: "conversation",
            text: "Use both files",
            uploadIds: ["uploaded-1", "uploaded-2"],
          },
        });
      expect(selected).toEqual(["first.bin", "second.bin"]);
    } finally {
      sendResponse.resolve();
    }
    expect(selected).toEqual(["first.bin", "second.bin"]);
    await expect(send).toHaveCount(first ? 1 : 0);
    if (first) {
      await expect(send).toBeDisabled();
    }
    await expect(attach).toBeEnabled();
    admitted = true;
    await expect(editor).toHaveText("");
    await expect(page.getByText(/Waiting for message acceptance/)).toHaveCount(
      0,
    );
    await expect(
      page.getByRole("button", { name: "Remove second.bin" }),
    ).toHaveCount(0);
    await expect(
      page.getByRole("log").getByText("second.bin", { exact: true }),
    ).toBeVisible();
    await expect(
      page.getByRole("log").getByText("Use both files", { exact: true }),
    ).toHaveCount(1);
    expect(sends).toBe(1);
    expect(selected).toEqual(["first.bin", "second.bin"]);
  });
}

test("a lost first upload receipt keeps the file after the first Chat header arrives", async ({
  page,
}) => {
  await installChatChanges(page);
  let established = false;
  let sends = 0;
  await page.route("**/api/chat-attachments/upload?**", async (route) => {
    established = true;
    await route.abort();
  });
  await page.route(chatRpc, async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    const current = established
      ? attachmentContainerInput
      : firstAttachmentContainerInput;
    let value: unknown;
    switch (method) {
      case "auth.identity":
        value = containerUser;
        break;
      case "computers.get":
        if (firstAttachmentContainerInput.initial.type !== "detail") {
          throw new Error("Missing Agent detail");
        }
        value = firstAttachmentContainerInput.initial.agent;
        break;
      case "conversations.region":
      case "conversations.activity":
        value = current.initialConversation;
        break;
      case "conversations.messages":
        value = current.initialMessages;
        break;
      case "conversations.model":
        value = {};
        break;
      case "conversations.send":
        sends++;
        break;
      default:
        throw new Error(`Unexpected fixture request: ${method}`);
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(value) } },
    });
  });
  await page.goto(
    "/iframe.html?id=chat-container-transport--first-attachments&viewMode=story",
  );
  const editor = page.getByRole("textbox", { name: "Message", exact: true });
  const send = page.getByRole("button", { name: "Send", exact: true });
  await editor.fill("Keep the attachment");
  await editor.evaluate((node) => {
    const clipboardData = new DataTransfer();
    clipboardData.items.add(
      new File(["draft"], "lost.bin", { type: "application/octet-stream" }),
    );
    node.dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData,
        bubbles: true,
        cancelable: true,
      }),
    );
  });
  await expect(
    page.getByRole("alert").filter({ hasText: "Could not upload" }),
  ).toBeVisible();
  await notifyChatChange(page);
  await expect(page.getByRole("button", { name: "waiting.gif" })).toBeVisible();
  await expect(
    page.getByRole("alert").filter({ hasText: "Could not upload" }),
  ).toBeVisible();
  await expect(send).toBeDisabled();
  await expect(editor).toHaveText("Keep the attachment");
  await page.getByRole("button", { name: "Remove lost.bin" }).click();
  await expect(send).toBeEnabled();
  expect(sends).toBe(0);
});

test("sending again refreshes the failed attachment stage from the frozen draft", async ({
  page,
}) => {
  await installChatChanges(page);
  let uploads = 0;
  const submitted: unknown[] = [];
  await page.route("**/api/chat-attachments/upload?**", async (route) => {
    uploads++;
    await route.fulfill({
      status: 201,
      json: { uploadId: `upload-${uploads}`, conversationId: "conversation" },
    });
  });
  await page.route(chatRpc, async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    if (method === "conversations.send") {
      submitted.push(route.request().postDataJSON());
      if (submitted.length === 1) {
        await route.fulfill({
          status: 412,
          json: {
            error: superjson.serialize({
              code: -32012,
              message: "Select the attachments again",
              data: {
                code: "PRECONDITION_FAILED",
                reason: "DOMAIN_REASON_ATTACHMENT_RESELECTION_REQUIRED",
              },
            }),
          },
        });
      } else {
        await route.fulfill({
          json: {
            result: {
              data: superjson.serialize({
                id: "retry-accepted",
                requestId: (
                  route.request().postDataJSON() as {
                    json: { requestId: string };
                  }
                ).json.requestId,
                conversationId: "conversation",
              }),
            },
          },
        });
      }
      return;
    }
    if (attachmentContainerInput.initial.type !== "detail") {
      throw new Error("Missing Agent detail");
    }
    const reads: Record<string, unknown> = {
      "auth.identity": containerUser,
      "computers.get": attachmentContainerInput.initial.agent,
      "conversations.region": attachmentContainerInput.initialConversation,
      "conversations.activity": attachmentContainerInput.initialConversation,
      "conversations.messages": attachmentContainerInput.initialMessages,
      "conversations.model": {},
    };
    if (!method || !(method in reads)) {
      throw new Error(`Unexpected request: ${method}`);
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(reads[method]) } },
    });
  });
  await page.goto(
    "/iframe.html?id=chat-container-transport--attachments&viewMode=story",
  );
  const editor = page.getByRole("textbox", { name: "Message", exact: true });
  const send = page.getByRole("button", { name: "Send", exact: true });
  const input = page.locator('input[type="file"]');
  const file = {
    name: "draft.bin",
    mimeType: "application/octet-stream",
    buffer: Buffer.from("draft"),
  };
  await editor.fill("Keep my draft");
  await input.setInputFiles(file);
  await send.click();
  const failed = page.getByRole("button", { name: "Delivery failed" });
  await expect(failed).toBeVisible();
  await expect(editor).toHaveText("");
  await expect(send).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Attach files" }),
  ).toBeEnabled();
  expect(uploads).toBe(1);
  expect(submitted).toMatchObject([{ json: { uploadIds: ["upload-1"] } }]);
  await failed.click();
  await page.getByRole("menuitem", { name: "Send again" }).click();
  await expect
    .poll(() => submitted)
    .toMatchObject([
      { json: { uploadIds: ["upload-1"] } },
      { json: { uploadIds: ["upload-2"] } },
    ]);
});

for (const mode of ["unavailable", "omitted", "lost"] as const) {
  test(`Chat keeps the attachment action and text Send when upload availability is ${mode}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await installChatChanges(page);
    let available = mode === "omitted" ? void 0 : mode === "lost";
    const sent: unknown[] = [];
    let uploads = 0;
    let pickers = 0;
    page.on("filechooser", () => pickers++);
    await page.route("**/api/chat-attachments/upload?**", async (route) => {
      uploads++;
      await route.abort();
    });
    await page.route(chatRpc, async (route) => {
      const method = new URL(route.request().url()).pathname.split("/").at(-1);
      let value: unknown;
      switch (method) {
        case "auth.identity":
          value = containerUser;
          break;
        case "computers.get":
          if (containerInput.initial.type !== "detail") {
            throw new Error("Fixture requires Agent detail");
          }
          value = containerInput.initial.agent;
          break;
        case "conversations.region":
        case "conversations.activity":
          value = {
            ...containerInput.initialConversation,
            header: {
              ...containerInput.initialConversation.header,
              attachmentUploadAvailable: available,
            },
            closedInputs:
              mode === "lost" && !available ? ["retained-input"] : void 0,
            inputs:
              mode === "lost" && available
                ? attachmentContainerInput.initialConversation.inputs
                : [],
          };
          break;
        case "conversations.messages":
          value = containerInput.initialMessages;
          break;
        case "conversations.model":
          value = {};
          break;
        case "conversations.send":
          sent.push(route.request().postDataJSON());
          value = {
            id: "accepted",
            requestId: (
              route.request().postDataJSON() as { json: { requestId: string } }
            ).json.requestId,
            conversationId: "conversation",
          };
          break;
        default:
          throw new Error(`Unexpected attachment fixture request: ${method}`);
      }
      await route.fulfill({
        json: { result: { data: superjson.serialize(value) } },
      });
    });
    const story =
      mode === "lost"
        ? "attachments"
        : mode === "omitted"
          ? "enqueue-failure"
          : "unavailable-attachments";
    await page.goto(
      `/iframe.html?id=chat-container-transport--${story}&viewMode=story`,
    );
    const attach = page.getByRole("button", {
      name: "Attach files",
      exact: true,
    });
    const editor = page.getByRole("textbox", { name: "Message", exact: true });
    const send = page.getByRole("button", { name: "Send", exact: true });
    const error = page.getByRole("alert").filter({
      hasText: "File attachments are unavailable in this conversation.",
    });
    await expect(attach).toBeEnabled();
    await editor.fill("Keep this draft");
    if (mode === "lost") {
      const retainedInput = page.getByRole("button", { name: "waiting.gif" });
      await expect(retainedInput).toBeVisible();
      const file = {
        name: "retained.txt",
        mimeType: "text/plain",
        buffer: Buffer.from("fixture"),
      };
      const chooseFile = async (): Promise<void> => {
        const chooser = page.waitForEvent("filechooser");
        await attach.click();
        const picker = await chooser;
        await picker.setFiles(file);
        await expect(page.locator('input[type="file"]')).toHaveValue("");
      };
      await chooseFile();
      const remove = page.getByRole("button", { name: "Remove retained.txt" });
      await expect(remove).toBeEnabled();
      available = false;
      await notifyChatChange(page);
      // The same Activity update closes this retained input and changes availability.
      await expect(retainedInput).toHaveCount(0);
      await expect(send).toBeDisabled();
      await expect(
        page.getByRole("alert").filter({ hasText: "Could not upload" }),
      ).toBeVisible();
      await expect(editor).toHaveText("Keep this draft");
      await expect(remove).toBeEnabled();
      expect(pickers).toBe(1);
      expect(uploads).toBe(1);
      expect(sent).toHaveLength(0);
      available = true;
      await notifyChatChange(page);
      await expect(retainedInput).toBeVisible();
      await expect(error).toHaveCount(0);
      await expect(remove).toBeEnabled();
      await remove.click();
      await expect(remove).toHaveCount(0);
      await chooseFile();
      await expect(remove).toBeEnabled();
      expect(pickers).toBe(2);
      await remove.click();
    } else {
      await expect(error).toHaveCount(0);
      await attach.press("Enter");
      await expect(error).toBeVisible();
      expect(pickers).toBe(0);
    }
    await expect(editor).toHaveText("Keep this draft");
    await send.click();
    await expect(editor).toHaveText("");
    await expect.poll(() => sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({ json: { text: "Keep this draft" } });
    expect(sent[0]).not.toMatchObject({
      json: { uploadIds: expect.anything() },
    });
    expect(uploads).toBe(mode === "lost" ? 2 : 0);
    await expect(attach).toBeEnabled();
  });
}

test("permissions can be saved independently of model discovery", async ({
  page,
}) => {
  let savedMode: number | null = null;
  await page.route(chatRpc, async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    let value: unknown;
    switch (method) {
      case "auth.identity":
        value = containerUser;
        break;
      case "computers.get":
        if (containerInput.initial.type !== "detail") {
          throw new Error("Missing fixture Agent");
        }
        value = containerInput.initial.agent;
        break;
      case "conversations.activity":
      case "conversations.region":
        value = containerInput.initialConversation;
        break;
      case "conversations.messages":
        value = containerInput.initialMessages;
        break;
      case "conversations.model":
        value = {
          target: {
            conversationId: "conversation",
            launchOperationId: "fixture-launch",
            native: { snapshotId: "snapshot", nativeSessionId: "native" },
          },
          options: { choices: [], permissionModes: [3, 2, 1] },
          savedTuning:
            savedMode === null ? void 0 : { permissionMode: savedMode },
        };
        break;
      case "conversations.saveModel": {
        const payload = route.request().postDataJSON() as {
          json: {
            requestId: string;
            modelId?: string;
            tuning: { permissionMode?: number };
          };
        };
        expect(payload.json.modelId).toBeUndefined();
        expect(payload.json.tuning).toEqual({ permissionMode: 3 });
        savedMode = 3;
        value = {
          requestId: payload.json.requestId,
          tuning: { permissionMode: savedMode },
        };
        break;
      }
      default:
        throw new Error(`Unexpected request: ${method ?? "missing method"}`);
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(value) } },
    });
  });
  await page.goto(
    "/iframe.html?id=chat-container-transport--enqueue-failure&viewMode=story",
  );
  await page.getByRole("button", { name: /^Activity: / }).click();
  const row = page.getByRole("button", { name: /^Permissions/ });
  await expect(row).toHaveText("Permissions");
  await row.click();
  const picker = page.getByRole("dialog", {
    name: "Change permissions",
    exact: true,
  });
  await expect(
    picker.getByRole("radio", { name: "Approve for me" }),
  ).not.toBeChecked();
  await picker.getByText("Ask for approval", { exact: true }).click();
  await picker.getByRole("button", { name: "Save", exact: true }).click();
  await expect(row).toContainText("Ask for approval");
  await expect(row).toBeFocused();
});

for (const width of [390, 1280]) {
  test(`model picker opens above Activity and highlights the selection at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    const current = { id: "fixture-a", label: "Fixture Model A" };
    const alternative = { id: "fixture-b", label: "Fixture Model B" };
    const saveRequested = Promise.withResolvers<void>();
    const approveSave = Promise.withResolvers<void>();
    let saved = current;
    let saves = 0;
    const unexpected: string[] = [];
    await page.route(chatRpc, async (route) => {
      const method = new URL(route.request().url()).pathname.split("/").at(-1);
      let value: unknown;
      switch (method) {
        case "auth.identity":
          value = containerUser;
          break;
        case "computers.get":
          if (containerInput.initial.type !== "detail") {
            throw new Error("Missing fixture Agent");
          }
          value = containerInput.initial.agent;
          break;
        case "conversations.activity":
        case "conversations.region":
          value = containerInput.initialConversation;
          break;
        case "conversations.messages":
          value = containerInput.initialMessages;
          break;
        case "conversations.model":
          value = {
            target: {
              conversationId: "conversation",
              launchOperationId: "fixture-launch",
              native: { snapshotId: "snapshot", nativeSessionId: "native" },
            },
            current: saved,
            options: { choices: [current, alternative], permissionModes: [] },
          };
          break;
        case "conversations.saveModel": {
          const payload: unknown = route.request().postDataJSON();
          if (
            !payload ||
            typeof payload !== "object" ||
            !("json" in payload) ||
            !payload.json ||
            typeof payload.json !== "object" ||
            !("requestId" in payload.json) ||
            typeof payload.json.requestId !== "string" ||
            !("modelId" in payload.json) ||
            payload.json.modelId !== alternative.id
          ) {
            throw new Error(
              "Expected an explicit save for the alternative model",
            );
          }
          saves += 1;
          saveRequested.resolve();
          await approveSave.promise;
          saved = alternative;
          value = { requestId: payload.json.requestId, model: saved };
          break;
        }
        default:
          unexpected.push(method ?? "missing method");
          await route.abort();
          return;
      }
      await route.fulfill({
        json: { result: { data: superjson.serialize(value) } },
      });
    });
    await page.goto(
      "/iframe.html?id=chat-container-transport--enqueue-failure&viewMode=story",
    );
    const open = page.getByRole("button", {
      name: "Activity: Corgi",
      exact: true,
    });
    await open.click();
    const sheet = page.getByRole("dialog", { name: "Activity", exact: true });
    await expect(sheet.getByRole("link", { name: /Corgi/ })).toBeVisible();
    const model = sheet.getByRole("button", { name: /^Model/ });
    await expect(model).toContainText(current.label);
    await model.click();
    const picker = page.getByRole("dialog", {
      name: "Change model",
      exact: true,
    });
    const close = picker.getByRole("button", { name: "Close", exact: true });
    const cancel = picker.getByRole("button", { name: "Cancel", exact: true });
    await expect(cancel).toBeFocused();
    await expect(page.locator(".mantine-Drawer-content[inert]")).toBeVisible();
    await expect(picker.getByRole("link", { name: /Corgi/ })).toHaveCount(0);
    const selected = picker.locator("label").filter({ hasText: current.label });
    const other = picker
      .locator("label")
      .filter({ hasText: alternative.label });
    await expect(selected.getByRole("radio")).toBeChecked();
    const highlight = await selected.evaluate(
      (row) => getComputedStyle(row).backgroundColor,
    );
    const plain = await other.evaluate(
      (row) => getComputedStyle(row).backgroundColor,
    );
    expect(highlight).not.toBe(plain);
    await expect(selected).toHaveCSS("font-weight", "600");
    const indicator = selected.locator("span[aria-hidden]");
    const [rowBox, square, glyph] = await Promise.all([
      selected.boundingBox(),
      indicator.boundingBox(),
      indicator.locator("svg").boundingBox(),
    ]);
    if (!rowBox || !square || !glyph) {
      throw new Error("Expected a visible square checkmark");
    }
    expect(square.y + square.height / 2).toBeCloseTo(
      rowBox.y + rowBox.height / 2,
      0,
    );
    expect(glyph.x + glyph.width / 2).toBeCloseTo(
      square.x + square.width / 2,
      0,
    );
    expect(glyph.y + glyph.height / 2).toBeCloseTo(
      square.y + square.height / 2,
      0,
    );
    await other.click();
    await expect(other.getByRole("radio")).toBeChecked();
    await expect(other).toHaveCSS("background-color", highlight);
    await expect(selected).toHaveCSS("background-color", plain);
    await close.click();
    await expect(model).toBeFocused();
    await expect(model).toContainText(current.label);
    await model.click();
    await expect(selected.getByRole("radio")).toBeChecked();
    await other.click();
    await cancel.click();
    await expect(model).toContainText(current.label);
    expect(saves).toBe(0);
    await model.click();
    await other.click();
    await picker.getByRole("button", { name: "Save", exact: true }).click();
    await saveRequested.promise;
    try {
      await expect(close).toBeDisabled();
      await expect(cancel).toBeDisabled();
      await page.keyboard.press("Escape");
      await expect(picker).toBeVisible();
    } finally {
      approveSave.resolve();
    }
    await expect(model).toContainText(alternative.label);
    await expect(model).toBeFocused();
    expect(saves).toBe(1);
    expect(unexpected).toEqual([]);
  });
}

for (const state of ["stopped", "starting", "restoring"] as const) {
  test(`ordinary message submission remains available while Computer is ${state}`, async ({
    page,
  }) => {
    await installChatChanges(page);
    const initial = deferredContainerInput(state);
    const sends: unknown[] = [];
    const unexpected: string[] = [];
    await page.route(chatRpc, async (route) => {
      const method = new URL(route.request().url()).pathname.split("/").at(-1);
      let value: unknown;
      switch (method) {
        case "auth.identity":
          value = containerUser;
          break;
        case "computers.get":
          if (initial.initial.type !== "detail") {
            throw new Error("Missing fixture Agent");
          }
          value = initial.initial.agent;
          break;
        case "conversations.activity":
        case "conversations.region":
          value = initial.initialConversation;
          break;
        case "conversations.messages":
          value = initial.initialMessages;
          break;
        case "conversations.model":
          value = {};
          break;
        case "conversations.send":
          sends.push(route.request().postDataJSON());
          value = {
            id: "accepted",
            requestId: (
              route.request().postDataJSON() as { json: { requestId: string } }
            ).json.requestId,
            conversationId: "conversation",
          };
          break;
        default:
          unexpected.push(method ?? route.request().url());
          await route.abort();
          return;
      }
      await route.fulfill({
        json: { result: { data: superjson.serialize(value) } },
      });
    });
    await page.goto(
      `/iframe.html?id=chat-container-transport--${state}&viewMode=story`,
    );
    const input = page.getByRole("textbox", { name: "Message", exact: true });
    await expect(input).toBeEnabled();
    await expect(input).toHaveAttribute("aria-placeholder", /Corgi ·/);
    const text = `  ${state}: 준비되면 전달 🙂\\n `;
    await input.fill(text);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    await expect(input).toHaveText("");
    await expect(input).toBeFocused();
    await expect(
      page.getByRole("button", { name: "Stop", exact: true }),
    ).toHaveCount(0);
    await expect.poll(() => sends).toHaveLength(1);
    expect(sends[0]).toMatchObject({ json: { text } });
    expect(unexpected).toEqual([]);
  });
}

for (const width of [390, 1280]) {
  test(`recent-record error offers adjacent read-only recovery at ${width}`, async ({
    page,
  }, testInfo) => {
    await page.setViewportSize({ width, height: 844 });
    await page.clock.install();
    await page.clock.pauseAt(new Date());
    let recovered = false;
    let reads = 0;
    const unexpected: string[] = [];
    await page.route(chatRpc, async (route) => {
      const method = new URL(route.request().url()).pathname.split("/").at(-1);
      let value: unknown;
      switch (method) {
        case "auth.identity":
          value = containerUser;
          break;
        case "computers.get":
          if (containerInput.initial.type !== "detail") {
            throw new Error("Missing Agent");
          }
          value = containerInput.initial.agent;
          break;
        case "conversations.activity":
          value = containerInput.initialConversation;
          break;
        case "conversations.messages":
          value = containerInput.initialMessages;
          break;
        case "conversations.model":
          value = {};
          break;
        case "conversations.region":
          reads += 1;
          if (!recovered) {
            await route.fulfill({
              status: 500,
              json: {
                error: {
                  json: {
                    message: "Unavailable",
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
          value = containerInput.initialConversation;
          break;
        default:
          unexpected.push(method ?? route.request().url());
          await route.abort();
          return;
      }
      await route.fulfill({
        json: { result: { data: superjson.serialize(value) } },
      });
    });
    await page.goto(
      "/iframe.html?id=chat-container-transport--enqueue-failure&viewMode=story",
    );
    await page.getByRole("button", { name: /^Activity:/ }).click();
    const dialog = page.getByRole("dialog");
    const alert = dialog.getByRole("alert");
    await page.clock.runFor(1000);
    await expect(alert).toHaveText(/Could not load conversation records/);
    const retry = alert.getByRole("button", {
      name: "Read again",
      exact: true,
    });
    await expect(retry).toBeEnabled();
    await retry.scrollIntoViewIfNeeded();
    await expect(alert).toBeVisible();
    await page.screenshot({
      path: testInfo.outputPath("record-error.png"),
      animations: "disabled",
    });
    await retry.focus();
    await expect(retry).toBeFocused();
    const readsBeforeRetry = reads;
    recovered = true;
    await page.keyboard.press("Enter");
    await expect.poll(() => reads).toBeGreaterThan(readsBeforeRetry);
    await expect(alert).toHaveCount(0);
    expect(unexpected).toEqual([]);
  });
}

test("an unacknowledged send permits an identical second message and fails on its own deadline", async ({
  page,
}) => {
  await installChatChanges(page);
  await page.clock.install();
  const text = "Send this identical message 🙂";
  const firstStarted = Promise.withResolvers<void>();
  const release = Promise.withResolvers<void>();
  const secondStarted = Promise.withResolvers<void>();
  const sends: { requestId: string; conversationId?: string; text: string }[] =
    [];
  const observed: string[] = [];
  const closures: string[] = [];
  const unexpected: string[] = [];
  await page.route(chatRpc, async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    let value: unknown;
    switch (method) {
      case "conversations.send": {
        const draft = superjson.deserialize<(typeof sends)[number]>(
          route.request().postDataJSON() as ReturnType<
            typeof superjson.serialize
          >,
        );
        sends.push(draft);
        if (sends.length === 1) {
          firstStarted.resolve();
          await release.promise;
          await route.abort("failed");
          return;
        }
        if (sends.length === 3) {
          await route.abort("failed");
          return;
        }
        secondStarted.resolve();
        value = {
          id: "confirmation-b",
          requestId: draft.requestId,
          conversationId: draft.conversationId ?? "conversation",
        };
        break;
      }
      case "conversations.readInputAttempt": {
        const input = new URL(route.request().url()).searchParams.get("input");
        const payload = (route.request().postDataJSON() ??
          JSON.parse(input ?? "{}")) as ReturnType<typeof superjson.serialize>;
        const key = superjson.deserialize<{ requestId: string }>(payload);
        observed.push(key.requestId);
        value = { disposition: 0, failure: 0, results: [] };
        break;
      }
      case "conversations.closeInputAttempt": {
        const key = superjson.deserialize<{ requestId: string }>(
          route.request().postDataJSON() as ReturnType<
            typeof superjson.serialize
          >,
        );
        closures.push(key.requestId);
        value = {
          disposition: InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_CLOSED,
          results: [],
        };
        break;
      }
      case "auth.identity":
        value = containerUser;
        break;
      case "computers.get":
        if (containerInput.initial.type !== "detail") {
          throw new Error("Fixture requires an Agent detail");
        }
        value = containerInput.initial.agent;
        break;
      case "conversations.region":
      case "conversations.activity":
        value = containerInput.initialConversation;
        break;
      case "conversations.model":
        value = {};
        break;
      case "conversations.messages":
        value = containerInput.initialMessages;
        break;
      default:
        unexpected.push(method ?? route.request().url());
        await route.abort();
        return;
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(value) } },
    });
  });

  await page.goto(
    "/iframe.html?id=chat-container-transport--enqueue-failure&viewMode=story",
  );
  const input = page.getByRole("textbox", { name: "Message", exact: true });
  const send = page.getByRole("button", { name: "Send", exact: true });
  await input.fill(text);
  await send.click();
  await firstStarted.promise;
  await expect(input).toBeFocused();
  await expect(input).toHaveText("");
  await input.fill(text);
  await expect(send).toBeEnabled();
  await send.click();
  await secondStarted.promise;
  expect(sends).toHaveLength(2);
  expect(sends.map((item) => item.text)).toEqual([text, text]);
  expect(sends[0]?.requestId).not.toBe(sends[1]?.requestId);

  const bubbles = page
    .locator("section[data-kind='user']")
    .filter({ hasText: text });
  await expect(bubbles).toHaveCount(2);
  release.resolve();
  await expect.poll(() => observed).toContain(sends[0]?.requestId);
  await page.clock.fastForward(31_000);
  await expect(
    bubbles.locator("button").filter({ hasText: /Delivery failed/i }),
  ).toHaveCount(1);
  await expect(
    page
      .locator("section[data-input-state='sending']")
      .filter({ hasText: text }),
  ).toHaveCount(1);
  expect(observed.every((requestId) => requestId === sends[0]?.requestId)).toBe(
    true,
  );
  expect(sends).toHaveLength(2);
  const failure = page.getByRole("button", { name: "Delivery failed" });
  await failure.click();
  await page.getByRole("menuitem", { name: "Send again" }).click();
  await expect.poll(() => sends).toHaveLength(3);
  const retry = sends[2]?.requestId;
  await expect.poll(() => observed).toContain(retry);
  await page.clock.fastForward(31_000);
  await expect(failure).toHaveCount(1);
  await failure.click();
  await page.getByRole("menuitem", { name: "Remove", exact: true }).click();
  await expect.poll(() => closures).toEqual([retry, sends[0]?.requestId]);
  await expect(bubbles).toHaveCount(1);
  expect(unexpected).toEqual([]);
});

test("a saved offline removal survives a retained row and closes it after reconnecting", async ({
  page,
}) => {
  await installChatChanges(page, false);
  let closed = false;
  const closures: unknown[] = [];
  await page.route(chatRpc, async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    let value: unknown;
    switch (method) {
      case "auth.identity":
        value = containerUser;
        break;
      case "computers.get":
        if (containerInput.initial.type !== "detail") {
          throw new Error("Missing Agent");
        }
        value = containerInput.initial.agent;
        break;
      case "conversations.messages":
        value = containerInput.initialMessages;
        break;
      case "conversations.model":
        value = {};
        break;
      case "conversations.activity":
      case "conversations.region":
        value = closed
          ? containerInput.initialConversation
          : containerFailure.initialConversation;
        break;
      case "conversations.closeInputAttempt":
        closures.push(route.request().postDataJSON());
        closed = true;
        value = {
          disposition: InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_CLOSED,
          results: [],
        };
        break;
      default:
        throw new Error(`Unexpected offline-removal request: ${method}`);
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(value) } },
    });
  });
  await page.goto("/index.html");
  await page.evaluate(async ({ id, email }) => {
    await new Promise<void>((resolve, reject) => {
      const open = indexedDB.open("chapchoo-chat-attempts", 1);
      open.onupgradeneeded = () => {
        open.result
          .createObjectStore("attempts", { keyPath: "key" })
          .createIndex("scope", "scope");
      };
      open.onerror = () =>
        reject(
          new Error("Could not open the fixture outbox", { cause: open.error }),
        );
      open.onsuccess = () => {
        const database = open.result;
        const transaction = database.transaction("attempts", "readwrite");
        const store = transaction.objectStore("attempts");
        for (const account of [id, email]) {
          const scope = JSON.stringify([account, "team", "agent"]);
          store.put({
            key: JSON.stringify([scope, "failed-request"]),
            scope,
            failure: true,
            removeRequested: true,
            attempt: {
              agentId: "agent",
              conversationId: "conversation",
              requestId: "failed-request",
              operationId: "failed-input",
              bubbleId: "failed-request",
              text: "Retained failed queue item",
              files: [],
              expiresAt: Date.now() - 30_000,
            },
          });
        }
        transaction.oncomplete = () => {
          database.close();
          resolve();
        };
        transaction.onabort = () =>
          reject(
            new Error("Could not seed the fixture outbox", {
              cause: transaction.error,
            }),
          );
      };
    });
  }, containerUser);
  await page.goto(
    "/iframe.html?id=chat-container-transport--removal-race&viewMode=story",
  );
  const outgoing = page
    .getByRole("log")
    .getByText("Retained failed queue item", { exact: true });
  await expect(outgoing).toHaveCount(1);
  expect(closures).toHaveLength(0);
  await page.evaluate(() =>
    window.dispatchEvent(new Event("chat-fixture-ready")),
  );
  await expect
    .poll(() => closures)
    .toMatchObject([
      { json: { requestId: "failed-request", operationId: "failed-input" } },
    ]);
  await expect(outgoing).toHaveCount(0);
});

test("Delete removes the queue item and invalidates only the earlier in-flight read", async ({
  page,
}) => {
  let deleted = false;
  let reads = 0;
  await installChatChanges(page);
  const captured = Promise.withResolvers<Route>();
  const released = Promise.withResolvers<void>();
  const unexpected: string[] = [];
  async function reply(route: Route, value: unknown): Promise<void> {
    await route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({ result: { data: superjson.serialize(value) } }),
    });
  }
  await page.route(chatRpc, async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    switch (method) {
      case "auth.identity":
        return reply(route, containerUser);
      case "computers.get":
        if (containerInput.initial.type !== "detail") {
          throw new Error("Missing Agent");
        }
        return reply(route, containerInput.initial.agent);
      case "conversations.messages":
        return reply(route, containerInput.initialMessages);
      case "conversations.model":
        return reply(route, {});
      case "conversations.region":
        return reply(route, containerInput.initialConversation);
      case "conversations.closeInputAttempt":
        deleted = true;
        return reply(route, {
          disposition: InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_CLOSED,
          results: [],
        });
      case "conversations.activity":
        reads++;
        if (reads === 1) {
          captured.resolve(route);
          await released.promise;
          return reply(route, containerFailure.initialConversation);
        }
        return reply(
          route,
          deleted
            ? containerInput.initialConversation
            : containerFailure.initialConversation,
        );
      default:
        unexpected.push(method ?? route.request().url());
        return route.abort();
    }
  });
  await page.goto(
    "/iframe.html?id=chat-container-transport--removal-race&viewMode=story",
  );
  await expect(
    page.getByText("Retained failed queue item", { exact: true }),
  ).toBeVisible();
  await captured.promise;
  await page.getByRole("button", { name: "Delivery failed" }).click();
  await page.getByRole("menuitem", { name: "Remove", exact: true }).click();
  await expect(page.locator("[data-input-operation]")).toHaveCount(0);
  released.resolve();
  await expect.poll(() => reads).toBeGreaterThanOrEqual(2);
  await expect(page.locator("[data-input-operation]")).toHaveCount(0);
  await expect(
    page.getByRole("textbox", { name: "Message", exact: true }),
  ).toBeEnabled();
  expect(unexpected).toEqual([]);
});

test("opens a task report while the transcript is idle", async ({
  page,
}, testInfo) => {
  await installChatChanges(page);
  // Storybook does not install the App Router's native History integration.
  await page.addInitScript(() => {
    const push = window.history.pushState.bind(window.history);
    const replace = window.history.replaceState.bind(window.history);
    window.history.pushState = (...args) => {
      push(...args);
      window.dispatchEvent(new PopStateEvent("popstate"));
    };
    window.history.replaceState = (...args) => {
      replace(...args);
      window.dispatchEvent(new PopStateEvent("popstate"));
    };
  });
  const summary = tasks.AgentTaskSummary.fromPartial({
    taskId: "cover-task",
    title: "Revise cover",
    revision: 1n,
    state: tasks.AgentTaskState.AGENT_TASK_STATE_ACTIVE,
  });
  const worker = tasks.WorkSessionRow.fromPartial({
    sessionId: "cover-worker",
    title: "Check the cover copy",
    state: "RUNNING",
    canStop: true,
    canInstruct: true,
  });
  const body = new TextEncoder().encode(
    JSON.stringify({
      type: "text",
      text:
        "I checked the cover copy. " +
        "Detailed findings. ".repeat(1900) +
        "End of report.",
    }) + "\n",
  );
  let listFailed = false;
  let originalSessionFinished = false;
  let instructionSettled = false;
  let olderWindowAvailable = false;
  let stopLookupFailed = false;
  let approvalUnavailable = true;
  let approvalLookups = 0;
  function timelineField(name: string, value: unknown) {
    const body = new TextEncoder().encode(JSON.stringify(value) + "\n");
    return { name, body, totalBytes: BigInt(body.length) };
  }
  function reviewPlan(completed: boolean) {
    return tasks.WorkSessionTimelineItem.fromPartial({
      ordinal: 4n,
      kind: "PLAN",
      fields: [
        timelineField("TOOL_OUTPUT", [
          {
            step: "Review the cover",
            status: completed ? "completed" : "inProgress",
          },
        ]),
      ],
    });
  }
  function checkCommand(completed: boolean) {
    const fields = [
      timelineField("TITLE", "Check cover command"),
      timelineField("TOOL_INPUT", { command: "check-cover" }),
      timelineField("STATUS", completed ? "completed" : "in_progress"),
    ];
    if (completed) {
      fields.push(
        timelineField("TOOL_OUTPUT", {
          aggregatedOutput: "Cover check passed",
          exitCode: 0,
        }),
      );
    }
    return tasks.WorkSessionTimelineItem.fromPartial({
      ordinal: 5n,
      kind: "TOOL",
      fields,
    });
  }
  await page.route(taskRpc, async (route) => {
    const payload = route.request().postDataJSON() as {
      json: { operation: string; payload: number[] };
    };
    switch (payload.json.operation) {
      case "work_get_limit":
        if (!stopLookupFailed) {
          stopLookupFailed = true;
          return route.fulfill({ status: 503, body: "Fixture offline" });
        }
        return taskResponse(
          route,
          tasks.WorkSessionLimitStatus.encode({
            limit: 5,
            isDefaultLimit: true,
          }).finish(),
        );
      case "work_approvals":
        approvalLookups += 1;
        if (approvalUnavailable) {
          return route.fulfill({
            status: 500,
            json: {
              error: {
                json: {
                  message: "Approval service unavailable",
                  code: -32603,
                  data: {
                    code: "INTERNAL_SERVER_ERROR",
                    path: "computers.tasks.command",
                    httpStatus: 500,
                  },
                },
              },
            },
          });
        }
        return taskResponse(
          route,
          tasks.WorkSessionLiveApprovals.encode(
            tasks.WorkSessionLiveApprovals.create(),
          ).finish(),
        );
      case "work_list": {
        if (!listFailed) {
          listFailed = true;
          return route.fulfill({ status: 503, body: "Fixture offline" });
        }
        const request = tasks.WorkSessionListRequest.decode(
          Uint8Array.from(payload.json.payload),
        );
        expect(request).toMatchObject({
          agentId: "agent",
          taskId: "cover-task",
        });
        if (request.sessionsBefore) {
          expect(request.sessionsBefore).toBe("cover-comparison");
          return taskResponse(
            route,
            tasks.WorkSessionList.encode(
              tasks.WorkSessionList.fromPartial({
                sessions: [
                  {
                    sessionId: "cover-initial",
                    title: "Inspect the original cover",
                    state: originalSessionFinished ? "FINISHED" : "RUNNING",
                  },
                ],
                limit: 5,
                isDefaultLimit: true,
                sessionCount: 3,
              }),
            ).finish(),
          );
        }
        return taskResponse(
          route,
          tasks.WorkSessionList.encode({
            sessions: [
              worker,
              tasks.WorkSessionRow.fromPartial({
                sessionId: "cover-comparison",
                title: "Compare the earlier cover",
                state: "FINISHED",
                canInstruct: true,
              }),
            ],
            limit: 5,
            isDefaultLimit: true,
            coordination: [],
            sessionCount: 3,
            nextSessionsBefore: "cover-comparison",
          }).finish(),
        );
      }
      case "work_history": {
        const request = tasks.WorkSessionTimelineRequest.decode(
          Uint8Array.from(payload.json.payload),
        );
        expect(request.scope?.sessionId).toBe(worker.sessionId);
        if (instructionSettled && request.before == null) {
          return taskResponse(
            route,
            tasks.WorkSessionTimeline.encode(
              tasks.WorkSessionTimeline.fromPartial({
                session: worker,
                items: Array.from({ length: 24 }, (_, index) => ({
                  ordinal: BigInt(index + 6),
                  kind: "ASSIGNMENT",
                  instructionText: `Review note ${index + 1}.`,
                })),
                nextBefore: 6n,
              }),
            ).finish(),
          );
        }
        if (instructionSettled) {
          expect(request.before).toBe(6n);
          if (!olderWindowAvailable) {
            return route.fulfill({ status: 503, body: "Older field changed" });
          }
          return taskResponse(
            route,
            tasks.WorkSessionTimeline.encode(
              tasks.WorkSessionTimeline.fromPartial({
                items: [
                  {
                    ordinal: 2n,
                    kind: "OWNER",
                    instructionText: "Keep the headline.",
                    instructionState: "UNCERTAIN",
                    resendInstructionId: "cover-instruction",
                  },
                  {
                    ordinal: 3n,
                    kind: "ASSISTANT",
                    fields: [
                      timelineField("CONTENT", {
                        type: "text",
                        text: "The revised cover is ready.",
                      }),
                      timelineField("STATUS", "completed"),
                    ],
                  },
                  reviewPlan(true),
                  checkCommand(true),
                ],
              }),
            ).finish(),
          );
        }
        return taskResponse(
          route,
          tasks.WorkSessionTimeline.encode(
            tasks.WorkSessionTimeline.fromPartial({
              session: worker,
              items: [
                {
                  ordinal: 1n,
                  kind: "ASSIGNMENT",
                  instructionText: "Check the cover.",
                },
                {
                  ordinal: 2n,
                  kind: "OWNER",
                  instructionText: "Keep the headline.",
                  instructionState: "PENDING",
                },
                {
                  ordinal: 3n,
                  kind: "ASSISTANT",
                  fields: [
                    {
                      name: "CONTENT",
                      body: new Uint8Array(),
                      totalBytes: BigInt(body.length),
                    },
                    timelineField("STATUS", "in_progress"),
                  ],
                },
                reviewPlan(false),
                checkCommand(false),
              ],
            }),
          ).finish(),
        );
      }
      case "work_field": {
        const { ordinal, offset } = tasks.WorkSessionTimelineMore.decode(
          Uint8Array.from(payload.json.payload),
        );
        expect(ordinal).toBe(3n);
        return taskResponse(
          route,
          tasks.WorkSessionTimelineField.encode({
            name: "CONTENT",
            body: body.slice(offset, offset + 32768),
            totalBytes: BigInt(body.length),
          }).finish(),
        );
      }
      case "list":
        return taskResponse(
          route,
          tasks.AgentTaskPage.encode({
            tasks: [summary],
            attention: 0,
          }).finish(),
        );
      case "get":
        return taskResponse(
          route,
          tasks.AgentTaskDetail.encode(
            tasks.AgentTaskDetail.fromPartial({ summary }),
          ).finish(),
        );
      case "activity":
        return taskResponse(
          route,
          tasks.AgentTaskActivity.encode(
            tasks.AgentTaskActivity.fromPartial({
              conversationId: "conversation",
              executions: [
                {
                  runId: "cover-run",
                  evidence: "Open the revised cover",
                  state:
                    tasks.AgentTaskExecutionState
                      .AGENT_TASK_EXECUTION_STATE_SUCCEEDED,
                  reportMessageId: "shared-message",
                  admittedAtMs: 1n,
                  finishedAtMs: 2n,
                },
              ],
            }),
          ).finish(),
        );
      default:
        throw new Error("Unexpected task operation " + payload.json.operation);
    }
  });
  await page.route(chatRpc, async (route) => {
    if (attachmentContainerInput.initial.type !== "detail") {
      throw new Error("Missing Agent");
    }
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    const reads: Record<string, unknown> = {
      "auth.identity": containerUser,
      "computers.get": attachmentContainerInput.initial.agent,
      "conversations.region": attachmentContainerInput.initialConversation,
      "conversations.activity": attachmentContainerInput.initialConversation,
      "conversations.messages": attachmentContainerInput.initialMessages,
      "conversations.model": {},
    };
    if (!method || !(method in reads)) {
      throw new Error("Unexpected request " + method);
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(reads[method]) } },
    });
  });
  await page.goto(
    "/iframe.html?id=chat-container-transport--task-report&viewMode=story",
  );
  await expect(page.locator("#message-shared-message")).toBeVisible();
  await expect.poll(() => approvalLookups).toBeGreaterThan(0);
  const retryApproval = page
    .getByRole("alert")
    .getByRole("button", { name: "Read again" });
  await expect(retryApproval).toBeVisible();
  approvalUnavailable = false;
  await retryApproval.click();
  await expect(retryApproval).toBeHidden();
  await page.evaluate(() => {
    // eslint-disable-next-line @typescript-eslint/unbound-method -- The probe forwards the original receiver with call.
    const original = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (options) {
      if (this.id === "message-shared-message") {
        document.body.dataset.openedReport = this.id;
      }
      original.call(this, options);
    };
  });
  const editor = page.getByRole("textbox", { name: "Message", exact: true });
  await editor.fill("Keep typing");
  await page.getByRole("button", { name: /^Activity: / }).click();
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(
    page.getByRole("button", { name: "Stop all work" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Revise cover" }).click();
  await expect(
    page.getByText("Could not load the work session."),
  ).toBeVisible();
  await page.getByRole("button", { name: "Try again" }).click();
  await page.getByRole("button", { name: "More sessions" }).click();
  const originalSession = page.getByRole("button", {
    name: /Inspect the original cover/,
  });
  await expect(originalSession).toContainText("Running");
  originalSessionFinished = true;
  await notifyChatChange(page);
  await expect(originalSession).toContainText("Finished");
  const session = page.getByRole("button", { name: /Check the cover copy/ });
  await expect(session.locator("[class*=harnessMark]")).toHaveCSS(
    "width",
    "20px",
  );
  await testInfo.attach("work-session-list", {
    body: await page.screenshot(),
    contentType: "image/png",
  });
  await expect(
    page.getByRole("button", { name: /Compare the earlier cover/ }),
  ).toBeVisible();
  await session.click();
  await expect(page.locator('[data-author="ASSIGNMENT"]')).toContainText(
    "Assignment",
  );
  await expect(page.locator('[data-author="OWNER"]')).toContainText(
    "Keep the headline.",
  );
  const reply = page.locator('[data-author="ASSISTANT"]');
  await expect(reply).toContainText("I checked the cover copy.");
  await expect(reply).toContainText("End of report.");
  await expect(page.getByText(/Plan · 0\/1/)).toBeVisible();
  await page.getByText("Check cover command", { exact: true }).click();
  await expect(
    page.getByText("Cover check passed", { exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Show full item" }),
  ).toHaveCount(0);
  await testInfo.attach("work-session-conversation", {
    body: await page.screenshot(),
    contentType: "image/png",
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(
    page.getByRole("button", { name: "Stop session" }),
  ).toBeVisible();
  await expect(reply).toContainText("I checked the cover copy.");
  await testInfo.attach("work-session-narrow-web", {
    body: await page.screenshot(),
    contentType: "image/png",
  });
  await page.setViewportSize({ width: 1280, height: 900 });
  await expect(page).toHaveURL(/workSession=cover-worker/);
  instructionSettled = true;
  await notifyChatChange(page);
  await expect(
    page.getByText("Review note 24.", { exact: true }),
  ).toBeVisible();
  await expect(reply).toContainText("End of report.");
  olderWindowAvailable = true;
  await page.getByRole("button", { name: "Try again", exact: true }).click();
  await expect(page.getByText(/Plan · 1\/1/)).toBeVisible();
  await expect(reply).toContainText("The revised cover is ready.");
  await expect(
    page.getByText("Cover check passed", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Resend instruction" }),
  ).toBeVisible();
  await expect(page.locator('[data-author="OWNER"]')).toContainText(
    "Outcome unconfirmed",
  );
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await expect(session).toBeVisible();
  await page.getByRole("button", { name: "Open the revised cover" }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(page.locator("body")).toHaveAttribute(
    "data-opened-report",
    "message-shared-message",
  );
  await expect(editor).toHaveText("Keep typing");
});
