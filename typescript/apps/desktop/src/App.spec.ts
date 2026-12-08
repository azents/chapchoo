import { expect, test } from "@playwright/test";
import type { Agent, Connection, Conversation } from "./desktop";
import type { Page } from "@playwright/test";

const first: Agent = {
  id: "first",
  name: "Atlas",
  handle: "atlas",
  imageAssetKey: "01-retriever",
  paletteKey: "butter",
};
const second: Agent = {
  id: "second",
  name: "Nova",
  handle: "nova",
  imageAssetKey: "03-corgi",
  paletteKey: "sage",
};

async function installFixture(
  page: Page,
  initialAgents: Agent[],
  mode: "standard" | "lost_ack" | "queued" = "standard",
): Promise<void> {
  await page.addInitScript(
    ({ initial, mode }) => {
      const agents = [...initial];
      const connections: Connection[] = [];
      const conversations = new Map<string, Conversation>();
      const texts = new Map<string, string>();
      const completed = new Map<string, string>();
      if (mode === "queued") {
        conversations.set("first", {
          id: "first-chat",
          source: "not_started",
          snapshot: null,
          activity: null,
          activeWorkId: null,
          completedInput: false,
          messages: [],
          pendingInput: {
            id: "first-input",
            conversationId: "first-chat",
            requestId: "retained-request",
            status: {
              delivery: "queued",
              preparationFailure: null,
              needsExecution: true,
            },
          },
          approvals: [],
        });
      }
      Object.defineProperty(window, "__TAURI_INTERNALS__", {
        value: {
          invoke(
            command: string,
            args: {
              agentId?: string;
              messageId?: string;
              inputId?: string;
              conversationId?: string;
              requestId?: string;
              source?: string;
              draft?: {
                agentId?: string;
                authenticationId?: string;
                name?: string;
                handle?: string;
                text?: string;
                requestId?: string;
                responderToken?: string;
                optionId?: string;
                conversationId?: string;
                snapshot?: string;
                workId?: string;
              };
            } = {},
          ): unknown {
            switch (command) {
              case "desktop_start":
                return {
                  codexSource:
                    sessionStorage.getItem("fixture-runtime") ?? "managed",
                };
              case "desktop_agents":
                return agents;
              case "desktop_profiles":
                return [
                  {
                    id: "portrait",
                    name: "Retriever",
                    assetKey: "01-retriever",
                  },
                ];
              case "desktop_connections":
                return connections;
              case "desktop_register_key": {
                const connection: Connection = {
                  id: "connection",
                  name: "OpenAI API key",
                  kind: "openai_api_key",
                };
                connections.push(connection);
                return connection;
              }
              case "desktop_create_agent": {
                if (args.draft?.authenticationId !== "connection") {
                  throw new Error("Fixture requires a connection");
                }
                const agent: Agent = {
                  id: "saved-agent",
                  name: args.draft.name ?? "",
                  handle: args.draft.handle ?? "",
                  paletteKey: "butter",
                  imageAssetKey: "01-retriever",
                };
                agents.push(agent);
                return agent;
              }
              case "desktop_codex_source":
                if (args.source) {
                  sessionStorage.setItem("fixture-runtime", args.source);
                }
                return;
              case "desktop_conversation": {
                const agentId = args.agentId ?? "";
                const conversation = conversations.get(agentId);
                return conversation
                  ? {
                      ...conversation,
                      completedInput:
                        Boolean(args.requestId) &&
                        completed.get(agentId) === args.requestId,
                    }
                  : null;
              }
              case "desktop_read_message": {
                const bytes = Array.from(
                  new TextEncoder().encode(
                    texts.get(args.messageId ?? "") ?? "",
                  ),
                );
                return { bytes, totalBytes: bytes.length };
              }
              case "desktop_send": {
                const agentId = args.draft?.agentId ?? "";
                const conversationId = `${agentId}-chat`;
                const inputId = `${agentId}-input`;
                if (conversations.has(agentId)) {
                  throw new Error("Fixture forbids a duplicate Send");
                }
                completed.set(agentId, args.draft?.requestId ?? "");
                texts.set(inputId, args.draft?.text ?? "");
                conversations.set(agentId, {
                  id: conversationId,
                  source: "ready",
                  snapshot: `${agentId}-snapshot`,
                  activity: "requires_action",
                  activeWorkId: `${agentId}-work`,
                  pendingInput: null,
                  completedInput: false,
                  messages:
                    mode === "lost_ack"
                      ? []
                      : [
                          {
                            id: inputId,
                            order: 1,
                            role: "user",
                          },
                        ],
                  approvals: [
                    {
                      responderToken: `${agentId}-responder`,
                      title: "Run a command?",
                      description: "Print a fixture greeting.",
                      choices: [{ id: "allow", label: "Allow once" }],
                    },
                  ],
                });
                if (mode === "lost_ack") {
                  throw new Error("Fixture dropped the acknowledgement");
                }
                return { id: inputId, conversationId };
              }
              case "desktop_resume": {
                const agentId = args.agentId ?? "";
                const conversation = conversations.get(agentId);
                const pending = conversation?.pendingInput;
                if (
                  !conversation ||
                  !pending ||
                  conversation.id !== args.conversationId ||
                  pending.id !== args.inputId ||
                  pending.requestId !== args.requestId
                ) {
                  throw new Error("Fixture requires the exact retained input");
                }
                texts.set(pending.id, "Same accepted text");
                completed.set(agentId, pending.requestId);
                conversations.set(agentId, {
                  ...conversation,
                  source: "ready",
                  snapshot: "resumed-snapshot",
                  pendingInput: null,
                  messages: [
                    {
                      id: pending.id,
                      order: 1,
                      role: "user",
                    },
                  ],
                });
                return;
              }
              case "desktop_stop": {
                const agentId = args.draft?.agentId ?? "";
                const conversation = conversations.get(agentId);
                if (
                  !conversation ||
                  args.draft?.conversationId !== conversation.id ||
                  args.draft.snapshot !== conversation.snapshot ||
                  args.draft.workId !== conversation.activeWorkId
                ) {
                  throw new Error("Fixture requires the exact displayed work");
                }
                conversations.set(agentId, {
                  ...conversation,
                  activity: "idle",
                  activeWorkId: null,
                  approvals: [],
                });
                return;
              }
              case "desktop_answer": {
                const agentId = args.draft?.agentId ?? "";
                const conversation = conversations.get(agentId);
                if (
                  !conversation ||
                  args.draft?.responderToken !== `${agentId}-responder` ||
                  args.draft.optionId !== "allow"
                ) {
                  throw new Error(
                    "Fixture requires the active Agent's approval",
                  );
                }
                const responseId = `${agentId}-response`;
                texts.set(responseId, "Hello from Codex.");
                conversations.set(agentId, {
                  ...conversation,
                  activity: "idle",
                  activeWorkId: null,
                  approvals: [],
                  messages: [
                    ...conversation.messages,
                    {
                      id: responseId,
                      order: 2,
                      role: "agent",
                    },
                  ],
                });
                return "answered";
              }
              default:
                throw new Error(`Unexpected desktop command ${command}`);
            }
          },
        },
      });
    },
    { initial: initialAgents, mode },
  );
}

test.use({ colorScheme: "dark" });

test("keeps the sidebar and content below the native window controls", async ({
  page,
}) => {
  await installFixture(page, []);
  await page.goto("/");
  const shell = page.locator("[data-sidebar-open]");
  await expect(shell).toHaveCSS("transition-property", "grid-template-columns");
  for (const width of [1120, 640]) {
    await page.setViewportSize({ width, height: 736 });
    const dragRegion = page.locator("[data-tauri-drag-region]");
    const layout = await dragRegion.evaluate((element) => {
      const drag = element.getBoundingClientRect();
      const sidebar = document.querySelector("aside");
      const sidebarBounds = sidebar?.getBoundingClientRect();
      return {
        dragStart: drag.left,
        dragBottom: drag.bottom,
        sidebarLeft: sidebarBounds?.left,
        sidebarTop: sidebarBounds?.top,
        dividerTop: sidebar && getComputedStyle(sidebar, "::after").top,
        navigationTop: sidebar?.querySelector("nav")?.getBoundingClientRect()
          .top,
        contentTop: document.querySelector("main")?.getBoundingClientRect().top,
      };
    });
    expect(layout.dragStart).toBeGreaterThanOrEqual(88);
    expect(layout.dragBottom).toBeGreaterThanOrEqual(48);
    expect(layout.sidebarLeft).toBe(0);
    expect(layout.sidebarTop).toBe(0);
    expect(layout.dividerTop).toBe("0px");
    expect(layout.navigationTop).toBeGreaterThanOrEqual(layout.dragBottom);
    expect(layout.contentTop).toBe(layout.dragBottom);

    const hideSidebar = page.getByRole("button", { name: "Hide sidebar" });
    const toggleCenter = await hideSidebar.evaluate((button) => {
      const bounds = button.getBoundingClientRect();
      return bounds.top + bounds.height / 2;
    });
    expect(toggleCenter).toBe(16);
    await hideSidebar.click();
    const showSidebar = page.getByRole("button", { name: "Show sidebar" });
    await expect(showSidebar).toHaveAttribute("aria-expanded", "false");
    await expect
      .poll(() =>
        page
          .locator("main")
          .evaluate((main) => main.getBoundingClientRect().left),
      )
      .toBe(0);
    await expect(
      page.getByRole("navigation", { name: "Agents on this Mac" }),
    ).toHaveCount(0);

    await showSidebar.click();
    await expect(
      page.getByRole("button", { name: "Hide sidebar" }),
    ).toHaveAttribute("aria-expanded", "true");
    await expect(
      page.getByRole("navigation", { name: "Agents on this Mac" }),
    ).toBeVisible();
  }
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(shell).toHaveCSS("transition-property", "none");
});

test("opens This Mac and saves an Agent only after connecting Codex", async ({
  page,
}) => {
  await installFixture(page, []);
  await page.goto("/");
  await expect(
    page.getByRole("heading", { name: "Create your first Agent" }),
  ).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute(
    "data-mantine-color-scheme",
    "dark",
  );
  const loadedFonts = await page.evaluate(
    async () =>
      (await document.fonts.load('400 1rem "Pretendard"', "This Mac")).length,
  );
  expect(loadedFonts).toBeGreaterThan(0);
  await page.getByRole("button", { name: "New Agent" }).click();
  const wizard = page.getByRole("dialog", { name: "New Agent" });
  await wizard
    .getByRole("textbox", { name: "Name", exact: true })
    .fill("Juniper");
  await wizard.getByRole("textbox", { name: "Handle" }).fill("juniper");
  await expect(
    wizard.getByRole("button", { name: "Create Agent" }),
  ).toBeDisabled();
  await wizard.getByRole("button", { name: "Add connection" }).click();
  await wizard.getByText("API key", { exact: true }).click();
  await wizard.getByLabel("OpenAI API key").fill("fixture-only");
  await wizard.getByRole("button", { name: "Connect Codex" }).click();
  await wizard.getByRole("button", { name: "Create Agent" }).click();
  await expect(page.getByRole("heading", { name: "Juniper" })).toBeVisible();
  await expect(
    page.getByRole("navigation").getByRole("button", { name: "Juniper" }),
  ).toBeVisible();
});

test("switches Agents, answers a native approval and preserves the selected runtime", async ({
  page,
}) => {
  await installFixture(page, [first, second]);
  await page.goto("/");
  const navigation = page.getByRole("navigation", {
    name: "Agents on this Mac",
  });
  await navigation.getByRole("button", { name: "Atlas" }).click();
  await page.getByRole("textbox", { name: "Message" }).fill("Say hello.");
  await page.getByRole("button", { name: "Send" }).click();
  await expect(page.getByText("Run a command?")).toBeVisible();
  await navigation.getByRole("button", { name: "Nova" }).click();
  await expect(page.getByRole("heading", { name: "Nova" })).toBeVisible();
  await expect(page.getByText("Run a command?")).toHaveCount(0);
  await navigation.getByRole("button", { name: "Atlas" }).click();
  await page.getByRole("button", { name: "Allow once" }).click();
  await expect(page.getByText("Hello from Codex.")).toBeVisible();
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("radio", { name: "Local Codex" }).check();
  await expect(page.getByRole("radio", { name: "Local Codex" })).toBeChecked();
  await page.reload();
  await page.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByRole("radio", { name: "Local Codex" })).toBeChecked();
});

test("stops only the work displayed for the selected Agent", async ({
  page,
}) => {
  await installFixture(page, [first, second]);
  await page.goto("/");
  const navigation = page.getByRole("navigation", {
    name: "Agents on this Mac",
  });
  for (const name of ["Atlas", "Nova"]) {
    await navigation.getByRole("button", { name }).click();
    await page
      .getByRole("textbox", { name: "Message" })
      .fill(`Work for ${name}`);
    await page.getByRole("button", { name: "Send" }).click();
    await expect(
      page.getByRole("button", { name: "Stop", exact: true }),
    ).toBeVisible();
  }
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Stop", exact: true }),
  ).toHaveCount(0);
  await navigation.getByRole("button", { name: "Atlas" }).click();
  await expect(
    page.getByRole("button", { name: "Stop", exact: true }),
  ).toBeVisible();
});

test("recovers the accepted Send after a lost acknowledgement and an Agent switch", async ({
  page,
}) => {
  await installFixture(page, [first, second], "lost_ack");
  await page.goto("/");
  const navigation = page.getByRole("navigation");
  await navigation.getByRole("button", { name: "Atlas" }).click();
  await page.getByRole("textbox", { name: "Message" }).fill("Send only once.");
  await page.getByRole("button", { name: "Send" }).click();
  await navigation.getByRole("button", { name: "Nova" }).click();
  await navigation.getByRole("button", { name: "Atlas" }).click();
  await expect(page.getByText("Run a command?", { exact: true })).toBeVisible();
  await expect(page.getByText("Send only once.", { exact: true })).toHaveCount(
    0,
  );
  await expect(page.getByRole("textbox", { name: "Message" })).toHaveValue("");
  await expect(
    page.getByRole("button", { name: "Retry submission" }),
  ).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Send" })).toBeDisabled();
});

test("resumes the exact queued input from a reopened installation", async ({
  page,
}) => {
  await installFixture(page, [first], "queued");
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await expect(page.getByRole("button", { name: "Send" })).toBeDisabled();
  await page.getByRole("button", { name: "Resume message" }).click();
  await expect(page.getByText("Same accepted text")).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Resume message" }),
  ).toHaveCount(0);
});
