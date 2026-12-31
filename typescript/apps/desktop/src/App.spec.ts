import * as Tasks from "@chapchoo/rpc-client/wire/computers";
import * as Notifications from "@chapchoo/rpc-client/wire/conversations";
import { GitHubWire as GitHub } from "@chapchoo/web-core/github-tools";
import { expect, test } from "@playwright/test";
import type { Agent, Connection } from "./desktop";
import type { Locator, Page } from "@playwright/test";

declare global {
  interface Window {
    fixtureTask?: (operation: string, payload: number[]) => Promise<number[]>;
    fixtureGitHub?: (operation: string, payload: number[]) => Promise<number[]>;
    fixtureNotifications?: (
      operation: string,
      payload: number[],
    ) => Promise<number[]>;
  }
}

const first: Agent = {
  id: "first",
  name: "Atlas",
  handle: "atlas",
  imageId: "portrait",
  imageAssetKey: "01-retriever",
  paletteKey: "butter",
};
const second: Agent = {
  id: "second",
  name: "Nova",
  handle: "nova",
  imageId: "corgi",
  imageAssetKey: "03-corgi",
  paletteKey: "sage",
};

async function installFixture(
  page: Page,
  initialAgents: Agent[],
  mode:
    | "standard"
    | "lost_ack"
    | "not_received"
    | "queued"
    | "working"
    | "rejected"
    | "prepared"
    | "notifications" = "standard",
): Promise<void> {
  await page.addInitScript(
    ({ initial, mode }) => {
      interface FixtureMessage {
        id: string;
        role: "user" | "agent";
        text: string;
        requestId?: string;
      }
      interface FixtureReceipt {
        id: string;
        conversationId: string;
        requestId: string;
        expiresAt?: string;
        lineageId?: string;
      }
      interface FixtureChat {
        receipt: FixtureReceipt;
        text: string;
        foreground: "idle" | "working" | "requiresAction" | "unavailable";
        messages: FixtureMessage[];
        pending: boolean;
        answered: boolean;
        stopRequestId?: string;
        savedModel?: {
          requestId: string;
          model: { id: string; label: string };
          tuning: Record<string, unknown>;
        };
      }
      const agents = [...initial];
      const prompts = new Map<string, string>();
      const connections: Connection[] = [];
      const conversations = new Map<string, FixtureChat>();
      const native = (
        agent: string,
      ): { snapshotId: string; nativeSessionId: string } => ({
        snapshotId: `${agent}-snapshot`,
        nativeSessionId: `${agent}-native`,
      });
      const encoder = new TextEncoder();
      let rejected = false;
      let rejectedModel = false;
      const request = (agent: string): string =>
        JSON.stringify({
          sessionId: native(agent).nativeSessionId,
          title: "Run a command?",
          description: "Print a fixture greeting.",
          options: [
            { optionId: "allow", name: "Allow once", kind: "allow_once" },
          ],
        }) + "\n";
      const chunk = (
        text: string,
        offset = 0,
      ): { offset: number; totalBytes: string; content: number[] } => {
        const bytes = encoder.encode(text);
        return {
          offset,
          totalBytes: String(bytes.length),
          content: Array.from(bytes.slice(offset)),
        };
      };
      const record = {
        kind: "request",
        nativeId: "permission",
        anchor: { ordinal: "1", index: "0" },
        updatedOrdinal: "1",
      };
      const options = ["fixture-default", "fixture-next"].map((id) => ({
        id,
        label: id === "fixture-default" ? "Fixture Default" : "Fixture Next",
        capabilities: {
          efforts: ["low", "high"],
          speeds: ["standard", "fast"],
        },
      }));

      if (mode === "queued") {
        conversations.set("first", {
          receipt: {
            id: "first-input",
            conversationId: "first-chat",
            requestId: "retained-request",
          },
          text: "Same accepted text",
          foreground: "unavailable",
          messages: [],
          pending: true,
          answered: false,
        });
      }

      const callbacks = new Map<number, (value: unknown) => void>();
      let nextCallback = 0;
      let device = false;
      let enabled = false;
      let invitation = false;
      let comparing = false;
      Object.defineProperty(window, "__TAURI_INTERNALS__", {
        value: {
          transformCallback(callback: (value: unknown) => void) {
            const id = ++nextCallback;
            callbacks.set(id, callback);
            return id;
          },
          unregisterCallback(id: number) {
            callbacks.delete(id);
          },
          invoke(
            command: string,
            args: {
              request?: { action: string; enabled?: boolean; id?: string };
              operation?: string;
              payload?: number[];
              agentId?: string;
              content?: string;
              agent?: string;
              handle?: string;
              candidate?: string;
              scope?: {
                agentId?: string;
                conversationId?: string;
                expectedConversationId?: string;
                source?: { agentId: string };
              };
              conversationId?: string;
              inputId?: string;
              events?: { id: number };
              messageId?: string;
              requestId?: string;
              key?: { agentId: string; requestId: string };
              source?: string;
              offset?: number;
              before?: object;
              read?: { scope: { source: { agentId: string } }; offset: number };
              window?: { type: string; order?: string; through?: string };
              draft?: {
                agentId?: string;
                scope?: { agentId: string; conversationId: string };
                target?: object;
                authenticationId?: string;
                name?: string;
                handle?: string;
                imageId?: string;
                paletteKey?: Agent["paletteKey"];
                text?: string;
                requestId?: string;
                responderToken?: string;
                answer?: { type: string; optionId?: string };
                modelId?: string;
                tuning?: Record<string, unknown>;
                expectedRequestId?: string;
                workId?: string;
              };
            } = {},
          ): unknown {
            const agentId =
              args.agentId ??
              args.scope?.agentId ??
              args.draft?.scope?.agentId ??
              args.draft?.agentId ??
              "";
            const chat = conversations.get(agentId);
            const conversationId = chat?.receipt.conversationId;
            switch (command) {
              case "desktop_chat_outbox_key":
                return Array.from({ length: 32 }, (_, index) => index);
              case "plugin:event|listen":
              case "plugin:event|unlisten":
                return Promise.resolve(1);
              case "desktop_remote": {
                switch (args.request?.action) {
                  case "pair":
                    invitation = true;
                    comparing = false;
                    break;
                  case "cancel":
                    invitation = false;
                    comparing = false;
                    break;
                  case "allow":
                    if (!comparing || args.request.id !== "attempt")
                      throw new Error("Missing approval");
                    invitation = false;
                    comparing = false;
                    device = true;
                    enabled = true;
                    break;
                  case "remove":
                    if (args.request.id !== "phone")
                      throw new Error("Wrong registration");
                    device = false;
                    break;
                  case "enable":
                    enabled = !!args.request.enabled;
                    break;
                  case "read":
                    comparing =
                      invitation && sessionStorage.getItem("claim") === "yes";
                    break;
                }
                return Promise.resolve({
                  address: "https://relay.chapchoo.com",
                  configured: true,
                  devices: device ? [["phone", "Test iPhone"]] : [],
                  enabled,
                  invitation: invitation
                    ? {
                        id: "attempt",
                        url: "chapchoo://pair/v1/fixture",
                        width: 3,
                        bits: [
                          true,
                          false,
                          true,
                          false,
                          true,
                          false,
                          true,
                          false,
                          true,
                        ],
                        expires: 1900000000,
                      }
                    : null,
                  comparison: comparing ? ["Test iPhone", "012345"] : null,
                });
              }
              case "workspace_preview":
                return args.handle && !args.agent
                  ? {
                      id: "",
                      name: args.handle,
                      owner: "",
                      path: `/Users/fixture/.chapchoo/agents/${args.handle}/workspace`,
                    }
                  : null;
              case "workspace_list":
                return {
                  root:
                    sessionStorage.getItem("workspace") ??
                    "/Users/fixture/.chapchoo",
                  items: [
                    {
                      id: "binding",
                      name: "Retriever",
                      owner: "This Mac",
                      path: "/Users/fixture/.chapchoo/agents/Retriever/workspace",
                    },
                  ],
                  available: true,
                  busy: false,
                  interrupted: false,
                  retained: [],
                };
              case "workspace_review":
                return {
                  id: "review",
                  count: 1,
                  bytes: 4096,
                  destination: "/Volumes/Agent disk/Chapchoo",
                };
              case "workspace_confirm":
                sessionStorage.setItem(
                  "workspace",
                  "/Volumes/Agent disk/Chapchoo",
                );
                return;
              case "desktop_start":
                return {
                  codexSource:
                    sessionStorage.getItem("fixture-runtime") ?? "managed",
                };
              case "desktop_agents":
                return agents;
              case "desktop_local_task_call":
                return (
                  window.fixtureTask?.(
                    args.operation ?? "",
                    args.payload ?? [],
                  ) ?? []
                );
              case "desktop_local_notification_state":
                return (
                  window.fixtureNotifications?.(
                    args.operation ?? "",
                    args.payload ?? [],
                  ) ?? []
                );
              case "desktop_notification_badge":
                return;
              case "desktop_local_github_call":
                return (
                  window.fixtureGitHub?.(
                    args.operation ?? "",
                    args.payload ?? [],
                  ) ?? []
                );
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
              case "desktop_client_connections":
                return [];
              case "desktop_check_agent_handle":
                return !agents.some((agent) => agent.handle === args.candidate);
              case "desktop_update_agent_profile": {
                const index = agents.findIndex((agent) => agent.id === agentId);
                const existing = agents[index];
                if (!existing || !args.draft?.name)
                  throw new Error("Fixture profile was not found");
                const updated = { ...existing, name: args.draft.name };
                agents[index] = updated;
                return updated;
              }
              case "desktop_get_system_prompt":
                return prompts.get(agentId) ?? "";
              case "desktop_save_system_prompt": {
                if (
                  args.content === undefined ||
                  args.content === "fixture save failure"
                )
                  throw new Error("Prompt could not be saved");
                prompts.set(agentId, args.content);
                return args.content;
              }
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
                if (args.draft?.authenticationId !== "connection")
                  throw new Error("Fixture requires a connection");
                const agent: Agent = {
                  id: "saved-agent",
                  name: args.draft.name ?? "",
                  handle: args.draft.handle ?? "",
                  imageId: args.draft.imageId ?? "portrait",
                  paletteKey: "butter",
                  imageAssetKey: "01-retriever",
                };
                agents.push(agent);
                return agent;
              }
              case "desktop_codex_source":
                if (args.source)
                  sessionStorage.setItem("fixture-runtime", args.source);
                return;
              case "chat_prepare":
                if (
                  (mode === "prepared" || mode === "notifications") &&
                  !chat
                ) {
                  conversations.set(agentId, {
                    receipt: {
                      id: "unused",
                      conversationId: `${agentId}-chat`,
                      requestId: "unused",
                    },
                    text: "",
                    foreground: "idle",
                    messages:
                      mode === "notifications"
                        ? Array.from({ length: 12 }, (_, index) => ({
                            id: `alert-${index + 1}`,
                            role: "agent",
                            text: `Notification ${index + 1}: ${"A full conversation row. ".repeat(12)}`,
                          }))
                        : [],
                    pending: false,
                    answered: false,
                  });
                }
                return;
              case "desktop_local_voice":
                return new Promise(() => {});
              case "chat_current":
                return {
                  savedAuthenticationId: "fixture-connection",
                  attachmentUploadAvailable: true,
                  capture: chat
                    ? {
                        conversationId,
                        snapshotId: chat.pending
                          ? null
                          : native(agentId).snapshotId,
                        native: chat.pending ? null : native(agentId),
                        state: chat.pending ? "notStarted" : "ready",
                        waitingForInput: chat.foreground === "requiresAction",
                        observed: {
                          foreground: chat.foreground,
                          workId:
                            chat.foreground === "working" ||
                            chat.foreground === "requiresAction"
                              ? `${agentId}-work`
                              : null,
                        },
                      }
                    : null,
                };
              case "chat_messages": {
                if (mode === "working" && agentId === "second" && chat)
                  throw new Error("Fixture transcript unavailable");
                const emit = callbacks.get(args.events?.id ?? 0);
                const messages = (chat?.messages ?? [])
                  .map((message, i) => ({
                    id: message.id,
                    role: message.role,
                    order: String(i + 1),
                    receivedAt: "1760000000000",
                    originalAcceptedAt: null,
                    totalBytes: String(encoder.encode(message.text).length),
                    text: message.text,
                    sourceInputId: message.requestId ? message.id : null,
                    sourceInputRequestId: message.requestId ?? null,
                  }))
                  .filter(
                    (message) =>
                      args.window?.type !== "after" ||
                      BigInt(message.order) > BigInt(args.window.order ?? 0),
                  );
                messages.forEach((message, index) =>
                  emit?.({ index, message: { type: "message", message } }),
                );
                emit?.({
                  index: messages.length,
                  message: {
                    type: "complete",
                    conversationId: conversationId ?? null,
                    reset: Boolean(
                      conversationId &&
                      args.scope?.expectedConversationId !== conversationId,
                    ),
                    through:
                      args.window?.through ??
                      String(chat?.messages.length ?? 0),
                  },
                });
                emit?.({ index: messages.length + 1, end: true });
                return null;
              }
              case "chat_inputs": {
                const reference = chat?.pending
                  ? { receipt: chat.receipt, acceptedAt: "1760000000000" }
                  : null;
                return {
                  inputs:
                    chat && reference
                      ? [
                          {
                            reference,
                            totalBytes: String(
                              encoder.encode(chat.text).length,
                            ),
                            attachments: [],
                          },
                        ]
                      : [],
                  latest: reference,
                  closedInputs: chat && !chat.pending ? [chat.receipt.id] : [],
                };
              }
              case "chat_read_input":
                return chunk(chat?.text ?? "", args.offset);
              case "chat_input_status":
                return chat?.pending &&
                  chat.receipt.requestId === args.requestId
                  ? {
                      receipt: chat.receipt,
                      observation: "accepted",
                      needsExecution: true,
                    }
                  : null;
              case "chat_read_attempt": {
                if (mode === "not_received" && args.key?.requestId) {
                  sessionStorage.setItem(
                    "fixture-observed-attempt",
                    args.key.requestId,
                  );
                }
                const matching =
                  args.key && conversations.get(args.key.agentId);
                return matching &&
                  matching.receipt.requestId === args.key?.requestId
                  ? { disposition: 1, acceptance: matching.receipt }
                  : { disposition: 0, acceptance: null };
              }
              case "chat_input_acceptance":
                return chat?.receipt.requestId === args.requestId
                  ? chat?.receipt
                  : null;
              case "chat_records":
                return !args.before &&
                  (chat?.answered || chat?.foreground === "requiresAction")
                  ? [record]
                  : [];
              case "chat_latest_plan":
                return null;
              case "chat_live_requests":
                return chat?.foreground === "requiresAction"
                  ? [
                      {
                        nativeId: "permission",
                        ordinal: "1",
                        responderToken: `${agentId}-responder`,
                        answerRequestId: null,
                      },
                    ]
                  : [];
              case "chat_fields": {
                const owner = args.scope?.source;
                if (!owner) throw new Error("Missing field owner");
                return [
                  {
                    field: "request",
                    updatedOrdinal: "1",
                    totalBytes: String(
                      encoder.encode(request(owner.agentId)).length,
                    ),
                  },
                ];
              }
              case "chat_read_field":
                if (!args.read) throw new Error("Missing scoped field");
                return chunk(
                  request(args.read.scope.source.agentId),
                  args.read.offset,
                );
              case "chat_historical_answer":
                return chat?.answered
                  ? { operationId: "answer", delivery: "delivered" }
                  : null;
              case "chat_read_answer":
                return chunk(
                  JSON.stringify({ type: "permission", optionId: "allow" }),
                  args.offset,
                );
              case "chat_send": {
                if (mode === "not_received") {
                  const previous =
                    sessionStorage.getItem("fixture-attempts") ?? "";
                  sessionStorage.setItem(
                    "fixture-attempts",
                    previous + "," + (args.draft?.requestId ?? ""),
                  );
                  throw new Error("Send never arrived");
                }
                if (mode === "rejected" && !rejected) {
                  rejected = true;
                  return { type: "rejected", error: "input_not_admitted" };
                }
                if (chat || !args.draft?.requestId)
                  throw new Error("Fixture forbids a duplicate Send");
                const receipt = {
                  id: `${agentId}-input`,
                  conversationId: `${agentId}-chat`,
                  requestId: args.draft.requestId,
                  expiresAt:
                    mode === "lost_ack"
                      ? String(Date.now() + 120_000)
                      : undefined,
                  lineageId:
                    mode === "lost_ack" ? `${agentId}-input` : undefined,
                };
                const text = args.draft.text ?? "";
                conversations.set(agentId, {
                  receipt,
                  text,
                  foreground:
                    mode === "working"
                      ? "working"
                      : mode === "lost_ack"
                        ? "unavailable"
                        : "requiresAction",
                  messages:
                    mode === "lost_ack"
                      ? []
                      : [
                          {
                            id: receipt.id,
                            role: "user",
                            text,
                            requestId: receipt.requestId,
                          },
                        ],
                  pending: mode === "lost_ack",
                  answered: false,
                });
                if (mode === "lost_ack")
                  throw new Error("Fixture dropped the acknowledgement");
                return { type: "accepted", receipt };
              }
              case "chat_resume_input":
                if (
                  !chat?.pending ||
                  conversationId !== args.scope?.conversationId ||
                  chat.receipt.id !== args.inputId ||
                  chat.receipt.requestId !== args.requestId
                )
                  throw new Error("Fixture requires the exact retained input");
                chat.pending = false;
                chat.foreground = "idle";
                chat.messages = [
                  {
                    id: chat.receipt.id,
                    role: "user",
                    text: chat.text,
                    requestId: chat.receipt.requestId,
                  },
                ];
                return;
              case "chat_stop":
                if (
                  !chat ||
                  !args.draft ||
                  args.draft.scope?.conversationId !== conversationId ||
                  JSON.stringify(args.draft.target) !==
                    JSON.stringify(native(agentId)) ||
                  args.draft.workId !== `${agentId}-work`
                )
                  throw new Error("Fixture requires the exact displayed work");
                chat.stopRequestId = args.draft.requestId;
                chat.foreground = "idle";
                return {
                  requestId: chat.stopRequestId,
                  conversationId,
                  workId: args.draft.workId,
                  target: native(agentId),
                  observation: "published",
                };
              case "chat_stop_result":
                return chat?.stopRequestId === args.requestId
                  ? { requestId: args.requestId, observation: "published" }
                  : null;
              case "chat_answer":
                if (
                  !chat ||
                  !args.draft ||
                  args.draft.scope?.conversationId !== conversationId ||
                  args.draft.responderToken !== `${agentId}-responder` ||
                  args.draft.answer?.type !== "permission" ||
                  args.draft.answer.optionId !== "allow"
                )
                  throw new Error(
                    "Fixture requires the active Agent's approval",
                  );
                chat.answered = true;
                chat.foreground = "idle";
                chat.messages.push({
                  id: `${agentId}-response`,
                  role: "agent",
                  text: "Hello from Codex.",
                });
                return {
                  id: "answer",
                  conversationId,
                  requestId: args.draft.requestId,
                  responderToken: args.draft.responderToken,
                  delivery: "accepted",
                };
              case "chat_model":
                return chat && !chat.pending
                  ? {
                      target: {
                        conversationId,
                        native: native(agentId),
                        launchOperationId: "launch",
                      },
                      model: chat.savedModel?.model ?? options[0],
                      savedRequestId: chat.savedModel?.requestId ?? null,
                      recoveryOperationId: null,
                      options,
                      tuning: chat.savedModel?.tuning ?? {},
                      permissionModes: [
                        "approve_for_me",
                        "full_access",
                        "ask_for_approval",
                      ],
                    }
                  : null;
              case "chat_save_model": {
                if (!rejectedModel) {
                  rejectedModel = true;
                  // The native command rejects with the serialized domain error.
                  // eslint-disable-next-line @typescript-eslint/only-throw-error
                  throw "conflict";
                }
                const model =
                  options.find(({ id }) => id === args.draft?.modelId) ??
                  chat?.savedModel?.model ??
                  options[0];
                if (
                  !chat ||
                  !model ||
                  !args.draft?.requestId ||
                  args.draft.expectedRequestId !== chat.savedModel?.requestId
                )
                  throw new Error("Model scope changed");
                chat.savedModel = {
                  model,
                  requestId: args.draft.requestId,
                  tuning: args.draft.tuning ?? {},
                };
                return chat.savedModel;
              }
              case "chat_model_result":
                return chat?.savedModel?.requestId === args.requestId
                  ? chat?.savedModel
                  : null;
              case "chat_system_prompt":
                return chat
                  ? {
                      agentId,
                      conversationId,
                      operationId: "launch",
                      executionId: "execution",
                      createdAt: "1760000000000",
                      appliedAt: null,
                      sources: [
                        {
                          role: "product",
                          text: "Fixture instruction evidence.",
                        },
                      ],
                      document: "Fixture instruction evidence.",
                    }
                  : null;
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
  await installFixture(page, [first]);
  await page.goto("/");
  const shell = page.locator("[data-sidebar-open]");
  await expect(shell).toHaveCSS("transition-property", "grid-template-columns");
  const settingsIcon = page
    .getByRole("button", { name: "Settings", exact: true })
    .locator("svg");
  const agentsIcon = page
    .getByRole("button", { name: "All Agents", exact: true })
    .locator("svg");
  await expect(settingsIcon).toHaveAttribute("aria-hidden", "true");
  await expect(settingsIcon).toHaveCSS(
    "width",
    await agentsIcon.evaluate((icon) => getComputedStyle(icon).width),
  );
  const navigation = page.getByRole("navigation", {
    name: "Agents on this Mac",
  });
  const serverRail = page.getByRole("navigation", { name: "Server accounts" });
  const railEdge = await serverRail.evaluate(
    (element) => element.getBoundingClientRect().right,
  );
  await expect(
    serverRail.getByRole("button", { name: "Add server" }),
  ).toBeVisible();
  const thisMac = serverRail.getByRole("button", { name: "This Mac" });
  await expect(thisMac).toHaveAttribute("aria-current", "true");
  const allAgents = navigation.getByRole("button", { name: "All Agents" });
  const firstAgent = navigation.getByRole("button", { name: first.name });
  await firstAgent.hover();
  await expect(allAgents).toHaveAttribute("aria-current", "page");
  await expect(firstAgent).not.toHaveCSS(
    "background-color",
    await allAgents.evaluate((item) => getComputedStyle(item).backgroundColor),
  );
  const allAgentsBounds = await allAgents.boundingBox();
  const firstAgentBounds = await firstAgent.boundingBox();
  if (!allAgentsBounds || !firstAgentBounds) {
    throw new Error("Expected both sidebar rows to be visible");
  }
  expect(
    firstAgentBounds.y - allAgentsBounds.y - allAgentsBounds.height,
  ).toBeGreaterThanOrEqual(4);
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
        navigationTop: sidebar?.querySelector("nav")?.getBoundingClientRect()
          .top,
        contentTop: document.querySelector("main")?.getBoundingClientRect().top,
        contentActionTop: document
          .querySelector("main button")
          ?.getBoundingClientRect().top,
        titleBounds: document
          .querySelector("#desktop-window-title")
          ?.getBoundingClientRect(),
      };
    });
    expect(layout.dragStart).toBeGreaterThanOrEqual(88);
    expect(layout.dragBottom).toBe(40);
    expect(layout.sidebarLeft).toBe(railEdge);
    expect(layout.sidebarTop).toBe(0);
    expect(layout.navigationTop).toBeGreaterThanOrEqual(layout.dragBottom);
    expect(layout.contentTop).toBe(0);
    expect(layout.contentActionTop).toBeGreaterThanOrEqual(layout.dragBottom);
    if (!layout.titleBounds) throw new Error("Expected a desktop window title");
    expect(layout.titleBounds.top).toBeLessThan(layout.dragBottom);
    const title = page.getByRole("heading", { name: "Agents", level: 1 });
    await expect(title).toBeVisible();
    await expect
      .poll(() =>
        title.evaluate((heading) => {
          const content = document.querySelector("main")?.firstElementChild;
          return (
            heading.getBoundingClientRect().left ===
            content?.getBoundingClientRect().left
          );
        }),
      )
      .toBe(true);

    const hideSidebar = page.getByRole("button", { name: "Hide sidebar" });
    const iconCenter = await hideSidebar.locator("svg").evaluate((icon) => {
      const bounds = icon.getBoundingClientRect();
      return bounds.top + bounds.height / 2;
    });
    expect(iconCenter).toBe(layout.dragBottom / 2);
    expect((layout.titleBounds.top + layout.titleBounds.bottom) / 2).toBe(
      iconCenter,
    );
    await hideSidebar.click();
    const showSidebar = page.getByRole("button", { name: "Show sidebar" });
    await expect(showSidebar).toHaveAttribute("aria-expanded", "false");
    const closedIconCenter = await showSidebar
      .locator("svg")
      .evaluate((icon) => {
        const bounds = icon.getBoundingClientRect();
        return bounds.top + bounds.height / 2;
      });
    expect(closedIconCenter).toBe(iconCenter);
    await expect
      .poll(() =>
        page
          .locator("main")
          .evaluate((main) => main.getBoundingClientRect().left),
      )
      .toBe(railEdge);
    await expect(thisMac).toBeVisible();
    await expect
      .poll(() =>
        showSidebar.evaluate((toggle) => {
          const heading = document.querySelector("#desktop-window-title");
          return (
            (heading?.getBoundingClientRect().left ?? 0) -
            toggle.getBoundingClientRect().right
          );
        }),
      )
      .toBe(8);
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
  const wizard = page.getByRole("main", { name: "New Agent" });
  await expect(wizard.getByRole("radio")).toHaveCount(1);
  await expect(
    wizard.getByRole("radio", { name: "Use this Mac" }),
  ).toBeChecked();
  await wizard.getByRole("button", { name: "Continue" }).click();
  await expect(wizard.getByRole("button", { name: "Continue" })).toBeDisabled();
  await wizard.getByRole("button", { name: "Connect", exact: true }).click();
  await wizard.getByText("API key", { exact: true }).click();
  await wizard.getByLabel("OpenAI API key").fill("fixture-only");
  await wizard.getByRole("button", { name: "Connect Codex" }).click();
  const connection = wizard.getByRole("group", { name: "Codex connection" });
  await expect(
    connection.getByText("Unverified", { exact: true }),
  ).toBeVisible();
  await expect
    .poll(() =>
      connection
        .locator("img")
        .evaluate((image: HTMLImageElement) => image.naturalWidth),
    )
    .toBeGreaterThan(0);
  await wizard.getByRole("button", { name: "Continue" }).click();
  await wizard
    .getByRole("textbox", { name: "Name", exact: true })
    .fill("Juniper");
  await wizard.getByRole("textbox", { name: "Handle" }).fill("juniper-dev");
  await expect(wizard.getByText("Handle available")).toBeVisible();
  await expect(
    wizard.getByText("/Users/fixture/.chapchoo/agents/juniper-dev/workspace"),
  ).toBeVisible();
  await wizard.getByRole("button", { name: "Create Agent" }).click();
  await expect(page.getByRole("main", { name: "Juniper" })).toBeVisible();
  await expect(
    page.getByRole("navigation").getByRole("button", { name: "Juniper" }),
  ).toBeVisible();
});

test("opens the Agent detail page and updates the saved profile", async ({
  page,
}) => {
  await installFixture(page, [first]);
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await page.getByRole("button", { name: "Activity: Atlas" }).click();
  await page.getByRole("link", { name: "Atlas Agent details" }).click();
  const details = page.getByRole("main", { name: "Atlas" });
  await expect(details.getByRole("heading", { name: "Atlas" })).toBeVisible();
  await details.getByRole("button", { name: "Edit profile" }).click();
  const editor = page.getByRole("dialog", { name: "Edit profile" });
  await editor.getByRole("textbox", { name: "Name" }).fill("Atlas Prime");
  await editor.getByRole("button", { name: "Save profile" }).click();
  await expect(
    page.getByRole("main", { name: "Atlas Prime" }).getByText("@atlas"),
  ).toBeVisible();
  await expect(
    page.getByRole("navigation").getByRole("button", { name: "Atlas Prime" }),
  ).toBeVisible();
});

test("inspects one Agent’s work and returns to its existing draft", async ({
  page,
}) => {
  const summary: Tasks.AgentTaskSummary = {
    taskId: "passport-task",
    title: "Passport check",
    summary: "Check the passport before leaving.",
    revision: 2n,
    state: Tasks.AgentTaskState.AGENT_TASK_STATE_ACTIVE,
    changedAtMs: 1n,
  };
  await page.exposeFunction(
    "fixtureTask",
    (operation: string, payload: number[]): number[] => {
      const bytes = Uint8Array.from(payload);
      if (operation === "list") {
        expect(Tasks.AgentTaskPageRequest.decode(bytes).agentId).toBe(first.id);
        return Array.from(
          Tasks.AgentTaskPage.encode({
            tasks: [summary],
            attention: Tasks.AgentTaskAttention.AGENT_TASK_ATTENTION_APPROVAL,
          }).finish(),
        );
      }
      if (operation === "get") {
        expect(Tasks.AgentTaskRequest.decode(bytes).taskId).toBe(
          summary.taskId,
        );
        return Array.from(
          Tasks.AgentTaskDetail.encode({
            summary,
            instruction: "Check the passport before leaving.",
            hasWorkingDocument: true,
            hasHandover: false,
          }).finish(),
        );
      }
      if (operation === "document") {
        expect(
          Tasks.AgentTaskDocumentRequest.decode(bytes).expectedRevision,
        ).toBe(2n);
        const text = new TextEncoder().encode("- [ ] Passport");
        return Array.from(
          Tasks.AgentTaskDocumentChunk.encode({
            bytes: text,
            totalBytes: text.length,
          }).finish(),
        );
      }
      if (operation === "activity") {
        return Array.from(
          Tasks.AgentTaskActivity.encode({
            schedules: [],
            canRunOnce: false,
            review: undefined,
            executions: [
              {
                runId: "run-1",
                cause:
                  Tasks.AgentTaskExecutionCause
                    .AGENT_TASK_EXECUTION_CAUSE_MANUAL,
                state:
                  Tasks.AgentTaskExecutionState
                    .AGENT_TASK_EXECUTION_STATE_QUEUED,
                dueAtMs: 1n,
                admittedAtMs: 1n,
              },
            ],
          }).finish(),
        );
      }
      throw new Error(`Unexpected task operation ${operation}`);
    },
  );
  await installFixture(page, [first]);
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await page.getByRole("textbox", { name: "Message" }).fill("Keep my draft.");
  await page.getByRole("button", { name: "Activity: Atlas" }).click();
  await expect(page.getByText("Passport check")).toBeVisible();
  await page.getByRole("button", { name: /View all/ }).click();
  await expect(
    page.getByRole("button", { name: "Review approval in chat", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: /Passport check/ }).click();
  await expect(
    page
      .getByText("Check the passport before leaving.")
      .filter({ visible: true }),
  ).toBeVisible();
  await expect(page.getByText("Passport", { exact: true })).toBeVisible();
  await expect(page.getByText(/Queued/).first()).toBeVisible();
  await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("textbox", { name: "Message" })).toHaveText(
    "Keep my draft.",
  );
});

test("edits exact Agent instructions, keeps a failed draft and clears the saved prompt", async ({
  page,
}) => {
  await installFixture(page, [first]);
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await page.getByRole("button", { name: "Activity: Atlas" }).click();
  await page.getByRole("link", { name: "Atlas Agent details" }).click();
  const row = page.getByRole("button", { name: "Edit system prompt" });
  const dialog = page.getByRole("dialog", { name: "System prompt" });
  const instructions = dialog.getByRole("textbox", { name: "Instructions" });
  const save = dialog.getByRole("button", { name: "Save", exact: true });
  await row.click();
  await instructions.fill("fixture save failure");
  await save.click();
  await expect(
    dialog.getByText(
      "The system prompt could not be saved. Your text is retained.",
    ),
  ).toBeVisible();
  await expect(instructions).toHaveValue("fixture save failure");
  const content = "  Use a formal tone.\n한국어 지침\n";
  await instructions.fill(content);
  await save.click();
  await expect(dialog).toBeHidden();
  await row.click();
  await expect(instructions).toHaveValue(content);
  await instructions.fill("");
  await save.click();
  await expect(dialog).toBeHidden();
  await row.click();
  await expect(instructions).toHaveValue("");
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
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(page.getByText("Run a command?")).toBeVisible();
  await navigation.getByRole("button", { name: "Nova" }).click();
  await expect(page.getByRole("main", { name: "Nova" })).toBeVisible();
  await expect(page.getByText("Run a command?")).toHaveCount(0);
  await navigation.getByRole("button", { name: "Atlas" }).click();
  await page.getByRole("radio", { name: /Allow once/ }).check();
  await page.getByRole("button", { name: "Send answers" }).click();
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
  await installFixture(page, [first, second], "working");
  await page.goto("/");
  const navigation = page.getByRole("navigation", {
    name: "Agents on this Mac",
  });
  for (const name of ["Atlas", "Nova"]) {
    await navigation.getByRole("button", { name }).click();
    await page
      .getByRole("textbox", { name: "Message" })
      .fill(`Work for ${name}`);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    if (name === "Atlas") {
      await expect(
        page.getByRole("log").getByText("Work for Atlas", { exact: true }),
      ).toBeVisible();
    } else {
      await expect(
        page.getByRole("button", {
          name: /Nova · Conversation could not be updated · Activity/,
        }),
      ).toBeVisible();
      await expect(page.getByRole("log").getByRole("alert")).toHaveCount(0);
    }
  }
  const activity = (agent: string): Locator =>
    page.getByRole("button", { name: new RegExp(`^${agent} ·`) });
  await activity("Nova").click();
  await page.getByRole("button", { name: "Stop work", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Stop work", exact: true }),
  ).toHaveCount(0);
  await page.keyboard.press("Escape");
  await navigation.getByRole("button", { name: "Atlas" }).click();
  await activity("Atlas").click();
  await expect(
    page.getByRole("button", { name: "Stop work", exact: true }),
  ).toBeEnabled();
});

test("recovers the accepted Send after a lost acknowledgement and an Agent switch", async ({
  page,
}) => {
  await installFixture(page, [first, second], "lost_ack");
  await page.goto("/");
  const navigation = page.getByRole("navigation");
  await navigation.getByRole("button", { name: "Atlas" }).click();
  await page.getByRole("textbox", { name: "Message" }).fill("Send only once.");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await navigation.getByRole("button", { name: "Nova" }).click();
  await navigation.getByRole("button", { name: "Atlas" }).click();
  const pending = page
    .getByRole("log")
    .getByText("Send only once.", { exact: true });
  await expect(pending).toHaveCount(1);
  await expect(pending).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Message" })).toHaveText("");
  await expect(
    page.getByRole("button", { name: "Delivery failed" }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Resume conversation" }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Send", exact: true }),
  ).toBeDisabled();
  await page.getByRole("textbox", { name: "Message" }).fill("A later draft");
  await expect(
    page.getByRole("button", { name: "Send", exact: true }),
  ).toBeEnabled();
});

test("an unacknowledged Send leaves an identical new draft independently sendable", async ({
  page,
}) => {
  await installFixture(page, [first], "not_received");
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  const editor = page.getByRole("textbox", { name: "Message" });
  const send = page.getByRole("button", { name: "Send", exact: true });
  for (let index = 0; index < 2; index++) {
    await editor.fill("Same text");
    await expect(send).toBeEnabled();
    await send.click();
    await expect(editor).toHaveText("");
  }
  const requests = async (): Promise<string[]> =>
    page.evaluate(() =>
      (sessionStorage.getItem("fixture-attempts") ?? "")
        .split(",")
        .filter(Boolean),
    );
  await expect.poll(requests).toHaveLength(2);
  const ids = await requests();
  expect(ids[0]).toBeTruthy();
  expect(ids[1]).toBeTruthy();
  expect(ids[1]).not.toBe(ids[0]);
  await expect(
    page.getByRole("log").getByText("Same text", { exact: true }),
  ).toHaveCount(2);
});

test("retries a rejected bubble with a fresh explicit Send", async ({
  page,
}) => {
  await installFixture(page, [first], "rejected");
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  const editor = page.getByRole("textbox", { name: "Message" });
  const send = page.getByRole("button", { name: "Send", exact: true });
  await editor.fill("Keep this rejected message.");
  await send.click();
  const failure = page.getByRole("button", { name: "Delivery failed" });
  await expect(failure).toBeVisible();
  await expect(editor).toHaveText("");
  await editor.fill("A new draft");
  await expect(send).toBeEnabled();
  await failure.click();
  await page.getByRole("menuitem", { name: "Send again" }).click();
  await expect(failure).toHaveCount(0);
  await expect(
    page
      .getByRole("log")
      .getByText("Keep this rejected message.", { exact: true }),
  ).toHaveCount(1);
  await expect(editor).toHaveText("A new draft");
});

test("clears a local storage failure after its retry delivers", async ({
  page,
}) => {
  await installFixture(page, [first]);
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await abortOutboxWrite(page, "first");
  const text = "Keep this draft after storage fails.";
  const failure = page.getByRole("button", { name: "Delivery failed" });
  await page.getByRole("textbox", { name: "Message" }).fill(text);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(failure).toBeVisible();
  await expect(page.getByRole("radio", { name: /Allow once/ })).toHaveCount(0);
  await failure.click();
  await page.getByRole("menuitem", { name: "Send again" }).click();
  await expect(page.getByRole("radio", { name: /Allow once/ })).toBeVisible();
  await expect(failure).toHaveCount(0);
  await expect(
    page.getByRole("log").getByText(text, { exact: true }),
  ).toHaveCount(1);
});

async function abortOutboxWrite(
  page: Page,
  kind: "first" | "failure",
): Promise<void> {
  await page.evaluate((kind) => {
    const put = Reflect.get<IDBObjectStore, "put">(
      IDBObjectStore.prototype,
      "put",
    );
    let failNext = true;
    IDBObjectStore.prototype.put = function (
      ...args: Parameters<typeof put>
    ): IDBRequest<IDBValidKey> {
      const request = put.apply(this, args);
      const value: unknown = args[0];
      const recordsFailure =
        typeof value === "object" &&
        value !== null &&
        "failure" in value &&
        value.failure === true;
      if (
        failNext &&
        this.transaction.db.name === "chapchoo-chat-attempts" &&
        (kind === "first" || recordsFailure)
      ) {
        failNext = false;
        sessionStorage.setItem("fixture-aborted-outbox-write", kind);
        this.transaction.abort();
      }
      return request;
    };
  }, kind);
}

test("shows deadline failure even when the outbox update aborts", async ({
  page,
}) => {
  await page.clock.install();
  await installFixture(page, [first], "not_received");
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await abortOutboxWrite(page, "failure");
  const failure = page.getByRole("button", { name: "Delivery failed" });
  await page
    .getByRole("textbox", { name: "Message" })
    .fill("This unconfirmed draft must expire.");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect
    .poll(() =>
      page.evaluate(() => sessionStorage.getItem("fixture-observed-attempt")),
    )
    .toBeTruthy();
  await expect(failure).toHaveCount(0);
  await page.clock.fastForward(31_000);
  await expect
    .poll(() =>
      page.evaluate(() =>
        sessionStorage.getItem("fixture-aborted-outbox-write"),
      ),
    )
    .toBe("failure");
  await expect(failure).toBeVisible();
  await failure.click();
  await expect(
    page.getByRole("menuitem", { name: "Send again" }),
  ).toBeEnabled();
  await expect(page.getByRole("menuitem", { name: "Remove" })).toBeEnabled();
});

test("opens model choices before the first message", async ({ page }) => {
  await installFixture(page, [first], "prepared");
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await page.getByRole("button", { name: "Activity: Atlas" }).click();
  const activity = page.getByRole("dialog", { name: "Activity" });
  await activity
    .getByRole("button", { name: /Model.*Fixture Default/ })
    .click();
  await expect(
    page
      .getByRole("dialog", { name: "Change model" })
      .getByText("Fixture Next", { exact: true }),
  ).toBeVisible();
});

test("keeps the same call when the desktop window becomes inactive", async ({
  page,
}) => {
  await installFixture(page, [first], "prepared");
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  const start = page.getByRole("button", { name: "Start voice conversation" });
  const end = page.getByRole("button", { name: "End voice conversation" });
  await start.click();
  await expect(end).toBeVisible();

  const visibility = (state: "visible" | "hidden"): Promise<void> =>
    page.evaluate((value) => {
      Object.defineProperty(document, "visibilityState", {
        configurable: true,
        value,
      });
      Object.defineProperty(document, "hidden", {
        configurable: true,
        value: value === "hidden",
      });
      document.dispatchEvent(new Event("visibilitychange"));
      window.dispatchEvent(new Event(value === "hidden" ? "blur" : "focus"));
    }, state);

  await visibility("hidden");
  await expect(end).toBeVisible();
  await visibility("visible");
  await expect(end).toBeVisible();
  await end.click();
  await expect(end).toHaveCount(0);
  await expect(start).toBeEnabled();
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
  await expect(
    page.getByRole("button", { name: "Send", exact: true }),
  ).toBeDisabled();
  await page.getByRole("button", { name: "Resume conversation" }).click();
  const message = page
    .getByRole("log")
    .getByText("Same accepted text", { exact: true });
  await expect(message).toHaveCount(1);
  await expect(message).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Resume conversation" }),
  ).toHaveCount(0);
});

test("keeps a short conversation above the composer when the window grows", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 1120, height: 736 });
  await installFixture(page, [first]);
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await page.getByRole("textbox", { name: "Message" }).fill("Say hello.");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await page.getByRole("radio", { name: /Allow once/ }).check();
  await page.getByRole("button", { name: "Send answers" }).click();

  const reply = page.getByRole("log").getByText("Hello from Codex.");
  const composer = page.getByRole("main", { name: "Atlas" }).locator("footer");
  await expect(reply).toBeVisible();
  for (const height of [736, 1000]) {
    await page.setViewportSize({ width: 1120, height });
    await expect
      .poll(async () => {
        const [message, footer] = await Promise.all([
          reply.boundingBox(),
          composer.boundingBox(),
        ]);
        if (!message || !footer) return undefined;
        const gap = footer.y - (message.y + message.height);
        return gap >= 0 && gap <= 32;
      })
      .toBe(true);
  }
});

test("shows a centered unread count and preserves the unread divider after the reader acknowledges messages", async ({
  page,
}) => {
  let readThrough = 0n;
  let firstRange = 0n;
  let releaseRead = (): void => {};
  const response = new Promise<void>((resolve) => {
    releaseRead = resolve;
  });
  let failedAdvance = false;
  let notificationReadFailures = 2;
  let muted = false;
  const state = (): Notifications.AgentNotificationState => ({
    agentId: first.id,
    conversationId: `${first.id}-chat`,
    readThrough,
    firstUnread:
      readThrough < 12n
        ? { receiptId: `alert-${readThrough + 1n}`, order: readThrough + 1n }
        : undefined,
    unreadCount: 12n - readThrough,
    muted,
  });
  await page.exposeFunction(
    "fixtureNotifications",
    async (operation: string, payload: number[]) => {
      if (operation === "read_notification_state") {
        const request = Notifications.NotificationStateRequest.decode(
          Uint8Array.from(payload),
        );
        if (request.agentId && notificationReadFailures > 0) {
          notificationReadFailures -= 1;
          throw new Error("Fixture temporarily lost the notification state");
        }
        return Array.from(
          Notifications.NotificationStatePage.encode({
            agents: [state()],
            unreadTotal: state().unreadCount,
            nextAgentId: undefined,
          }).finish(),
        );
      }
      if (operation === "advance_read_position") {
        const request = Notifications.AdvanceReadPositionRequest.decode(
          Uint8Array.from(payload),
        );
        if (request.through && !firstRange) {
          firstRange = request.through.order;
          await response;
        }
        if (request.through?.order === 12n && !failedAdvance) {
          failedAdvance = true;
          throw new Error("Fixture dropped the first jump acknowledgement");
        }
        if (request.through && request.through.order > readThrough) {
          readThrough = request.through.order;
        }
      }
      if (operation === "set_agent_mute") {
        muted = Notifications.SetAgentMuteRequest.decode(
          Uint8Array.from(payload),
        ).muted;
      }
      return Array.from(
        Notifications.AgentNotificationState.encode(state()).finish(),
      );
    },
  );
  await installFixture(page, [first], "notifications");
  await page.goto("/");
  const agent = page
    .getByRole("navigation", { name: "Agents on this Mac" })
    .getByRole("button", { name: "Atlas 12 new messages" });
  await expect(agent).toBeVisible();
  await agent.click();
  const marker = page.getByText("Read up to here");
  await expect(marker).toBeInViewport();
  const viewport = page.getByRole("log");
  await viewport.hover();
  await expect.poll(() => readThrough.toString()).toBe("0");
  const scrollbar = viewport
    .locator("..")
    .locator('[data-orientation="vertical"]');
  const thumb = scrollbar.locator('[data-state="visible"]');
  await expect(thumb).toBeVisible();
  const track = await scrollbar.boundingBox();
  const handle = await thumb.boundingBox();
  if (!track || !handle) throw new Error("Missing transcript scrollbar");
  const x = handle.x + handle.width / 2;
  const y = handle.y + handle.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await expect.poll(() => firstRange > 0n).toBe(true);
  // Hold the pointer past the timeout used for a discrete interaction.
  await page.waitForTimeout(300);
  await page.mouse.move(x, y + track.height * 0.15, { steps: 8 });
  await page.mouse.up();
  await expect(
    viewport.locator(`[data-message-id="alert-${firstRange + 1n}"]`),
  ).toBeInViewport();
  await page.getByRole("button", { name: /^Atlas ·/ }).click();
  const activity = page.getByRole("dialog", { name: "Activity" });
  await expect(activity).toBeVisible();
  releaseRead();
  await expect.poll(() => readThrough > firstRange).toBe(true);
  await page.keyboard.press("Escape");
  await expect(activity).toBeHidden();
  await page
    .getByRole("main", { name: "Atlas" })
    .getByRole("button", { name: /new messages/ })
    .click();
  await expect.poll(() => readThrough.toString()).toBe("12");
  await expect(marker).toHaveCount(1);
  await page.getByRole("button", { name: "Agent actions" }).click();
  await page.getByRole("menuitem", { name: "Mute notifications" }).click();
  await expect.poll(() => muted).toBe(true);
});

test("uses the shared Activity, History and settings for the local Agent", async ({
  page,
}) => {
  await installFixture(page, [first]);
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  await page
    .getByRole("textbox", { name: "Message" })
    .fill("Open the local fixture.");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Run a command?" }),
  ).toBeVisible();

  const opener = page.getByRole("button", { name: /^Atlas ·/ });
  await opener.click();
  const activity = page.getByRole("dialog", { name: "Activity" });
  await expect(
    activity.getByRole("button", { name: /Model.*Fixture Default/ }),
  ).toBeEnabled();
  await activity
    .getByRole("button", { name: /Model.*Fixture Default/ })
    .click();
  const picker = page.getByRole("dialog", { name: "Change model" });
  await picker.getByText("Fixture Next", { exact: true }).click();
  const saveModel = picker.getByRole("button", { name: "Save", exact: true });
  await saveModel.click();
  await expect(picker.getByRole("alert")).toBeVisible();
  await expect(saveModel).toBeEnabled();
  await saveModel.click();
  await expect(
    activity.getByRole("button", { name: /Model.*Fixture Next/ }),
  ).toBeEnabled();

  await activity.getByRole("button", { name: "Permissions" }).click();
  const permissions = page.getByRole("dialog", { name: "Change permissions" });
  await expect(
    permissions.getByText("Approve for me", { exact: true }),
  ).toBeVisible();
  await expect(
    permissions.getByText("Full Access", { exact: true }),
  ).toBeVisible();
  await permissions.getByText("Ask for approval", { exact: true }).click();
  await permissions.getByRole("button", { name: "Save", exact: true }).click();
  await expect(
    activity.getByRole("button", { name: /Permissions.*Ask for approval/ }),
  ).toBeEnabled();

  await activity.getByRole("button", { name: "System prompt" }).click();
  const prompt = page.getByRole("dialog", { name: /System prompt/ });
  await expect(prompt.getByText("Fixture instruction evidence.")).toBeVisible();
  await prompt.getByRole("button", { name: "Back" }).click();

  await activity.getByRole("button", { name: "Codex setup" }).click();
  const setup = page.getByRole("dialog", { name: /Codex setup/ });
  await setup
    .getByRole("radio", { name: "Existing Codex installation" })
    .check();
  await setup.getByRole("button", { name: "Save selection" }).click();
  await expect(
    setup.getByText("Selection saved", { exact: true }),
  ).toBeVisible();
  await setup.getByRole("button", { name: "Back" }).click();

  await activity.getByRole("button", { name: "Full history" }).click();
  const history = page.getByRole("dialog", { name: "Full history" });
  await expect
    .poll(() =>
      history.evaluate((element) => {
        const inset = Number.parseFloat(
          getComputedStyle(document.documentElement).getPropertyValue(
            "--desktop-header-height",
          ),
        );
        return Math.abs(element.getBoundingClientRect().top - inset);
      }),
    )
    .toBeLessThan(1);
  await expect(
    history.getByRole("button", { name: /Run a command/ }),
  ).toBeVisible();
  await history.getByRole("button", { name: "Close" }).click();
  await expect(activity).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(opener).toBeFocused();
});

test("finds newly authorized GitHub accounts on later pages and discards a changed sign-in", async ({
  page,
}) => {
  const registrationIds = { first: "first-app", second: "second-app" };
  const firstGrant = {
    id: "existing",
    login: "existing",
    accountId: 1n,
    signInRequired: false,
  };
  const pagedGrant = {
    id: "authorized",
    login: "paged-account",
    accountId: 2n,
    signInRequired: false,
  };
  const secondAppGrant = {
    id: "second",
    login: "other-app-account",
    accountId: 3n,
    signInRequired: false,
  };
  const settled = {
    id: "device",
    expiresAt: undefined,
    authorized: { grantId: pagedGrant.id },
  };
  let pollRequested = false;
  let finishPoll = (): void => {};
  const pollResponse = new Promise<void>((resolve) => {
    finishPoll = resolve;
  });
  let releaseAccounts = (): void => {};
  const firstAccountPage = new Promise<void>((resolve) => {
    releaseAccounts = resolve;
  });
  let finishFirstRepositoryPage = (): void => {};
  const firstRepositoryPage = new Promise<void>((resolve) => {
    finishFirstRepositoryPage = resolve;
  });
  let finishBotDiscovery = (): void => {};
  const botDiscovery = new Promise<void>((resolve) => {
    finishBotDiscovery = resolve;
  });
  let deviceStarts = 0;
  const cancellations: string[] = [];
  const grantPages: string[] = [];
  await page.exposeFunction(
    "fixtureGitHub",
    async (operation: string, payload: number[]) => {
      const request = Uint8Array.from(payload);
      switch (operation) {
        case "get_pat":
          return Array.from(
            GitHub.AgentGitHubPatSelection.encode({
              binding: undefined,
            }).finish(),
          );
        case "get_app":
          return Array.from(
            GitHub.AgentGitHubAppSelection.encode({
              binding: undefined,
            }).finish(),
          );
        case "list_pats":
          return Array.from(
            GitHub.GitHubPatGrants.encode({ items: [] }).finish(),
          );
        case "list_apps":
          return Array.from(
            GitHub.GitHubApps.encode({
              items: Object.entries(registrationIds).map(([name, id]) => ({
                id,
                name,
                scope: { personal: {} },
                clientId: "fixture",
                revision: "fixture",
              })),
            }).finish(),
          );
        case "list_grants": {
          const target = GitHub.GitHubAppGrantsRequest.decode(request);
          if (target.registrationId === registrationIds.second) {
            return Array.from(
              GitHub.GitHubAppGrants.encode({
                items: [secondAppGrant],
              }).finish(),
            );
          }
          grantPages.push(target.after ?? "");
          if (grantPages.length === 1) await firstAccountPage;
          return Array.from(
            GitHub.GitHubAppGrants.encode(
              target.after
                ? { items: [pagedGrant] }
                : { items: [firstGrant], nextAfter: firstGrant.id },
            ).finish(),
          );
        }
        case "start_device":
          deviceStarts += 1;
          if (deviceStarts === 1) {
            return Array.from(
              GitHub.GitHubDeviceSession.encode({
                id: settled.id,
                expiresAt: undefined,
                failed:
                  GitHub.GitHubDeviceFailure.GIT_HUB_DEVICE_FAILURE_ACCESS,
              }).finish(),
            );
          }
          return Array.from(
            GitHub.GitHubDeviceSession.encode(
              deviceStarts === 2
                ? settled
                : {
                    id: settled.id,
                    expiresAt: undefined,
                    pending: {
                      verificationUri: "https://github.com/login/device",
                      userCode: "ABCD-EFGH",
                      nextPollAt: { seconds: 0n, nanos: 0 },
                    },
                  },
            ).finish(),
          );
        case "poll_device":
          if (
            GitHub.GitHubDeviceRequest.decode(request).registrationId ===
            registrationIds.second
          ) {
            throw new Error("Fixture dropped the latest device poll");
          }
          pollRequested = true;
          await pollResponse;
          return Array.from(
            GitHub.GitHubDeviceSession.encode(settled).finish(),
          );
        case "cancel_device": {
          const target = GitHub.GitHubDeviceRequest.decode(request);
          cancellations.push(target.registrationId);
          return Array.from(
            GitHub.GitHubDeviceSession.encode({
              id: target.sessionId,
              expiresAt: undefined,
              cancelled: {},
            }).finish(),
          );
        }
        case "scope_choices": {
          const { installationId, bot } =
            GitHub.GitHubScopeChoicesRequest.decode(request);
          if (bot) await botDiscovery;
          if (installationId === 1n) await firstRepositoryPage;
          const installations = [1n, 2n].map((id) => ({
            id,
            accountId: id,
            account: `Account ${id}`,
            permissions: [],
          }));
          return Array.from(
            GitHub.GitHubScopeChoices.encode({
              installations: installationId === 0n ? installations : [],
              repositories:
                installationId === 0n
                  ? []
                  : [
                      {
                        id: installationId,
                        fullName: `fixture/repo-${installationId}`,
                      },
                    ],
              nextPage: 0,
              actorLogin: "other-app-account",
            }).finish(),
          );
        }
        default:
          throw new Error(`Unexpected GitHub fixture operation: ${operation}`);
      }
    },
  );
  await installFixture(page, [first]);
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Agents on this Mac" })
    .getByRole("button", { name: "Atlas" })
    .click();
  await page.getByRole("button", { name: /^Atlas ·/ }).click();
  await page
    .getByRole("dialog", { name: "Activity" })
    .getByRole("link", { name: /Agent details/ })
    .click();
  await page.getByRole("button", { name: "Connect GitHub" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("radio", { name: /Personal GitHub App/ }).click();
  const app = dialog.getByRole("combobox", { name: "GitHub App", exact: true });
  await app.click();
  await page.getByRole("option", { name: "first", exact: true }).click();
  await dialog.getByRole("button", { name: "Sign in to GitHub" }).click();
  const account = dialog.getByRole("combobox", {
    name: "GitHub account",
    exact: true,
  });
  await expect(
    dialog.getByText("GitHub sign-in ended.", { exact: false }),
  ).toBeVisible();
  releaseAccounts();
  await account.click();
  await expect(page.getByRole("option", { name: "@existing" })).toBeVisible();
  await page.getByRole("option", { name: "@existing" }).click();
  const findAccess = dialog.getByRole("button", {
    name: "Find available GitHub access",
  });
  const installation = dialog.getByRole("combobox", {
    name: "GitHub installation",
  });
  await findAccess.click();
  await expect(installation).toBeVisible();
  await dialog.getByRole("button", { name: "Change account" }).click();
  await dialog.getByRole("button", { name: "Sign in to GitHub" }).click();
  await expect(account).toHaveValue("@paged-account");
  await expect(installation).toBeHidden();
  expect(grantPages).toContain(firstGrant.id);

  await dialog.getByRole("button", { name: "Sign in to GitHub" }).click();
  await expect(dialog.getByText("ABCD-EFGH")).toBeVisible();
  await expect(findAccess).toBeDisabled();
  await expect.poll(() => pollRequested).toBe(true);
  await app.click();
  await page.getByRole("option", { name: "second", exact: true }).click();
  await expect.poll(() => cancellations).toEqual([registrationIds.first]);
  finishPoll();
  await expect(dialog.getByText("ABCD-EFGH")).toBeHidden();
  await account.click();
  await expect(
    page.getByRole("option", { name: "@other-app-account" }),
  ).toBeVisible();
  await expect(
    page.getByRole("option", { name: "@paged-account" }),
  ).toHaveCount(0);
  await page.getByRole("option", { name: "@other-app-account" }).click();
  await dialog.getByRole("button", { name: "Sign in to GitHub" }).click();
  await expect(dialog.getByRole("alert")).toContainText(
    "Could not check GitHub sign-in.",
  );
  await expect
    .poll(() => cancellations)
    .toEqual([registrationIds.first, registrationIds.second]);
  await dialog
    .getByRole("button", { name: "Find available GitHub access" })
    .click();
  await installation.click();
  await page.getByRole("option", { name: "Account 1" }).click();
  await expect(installation).toBeDisabled();
  finishFirstRepositoryPage();
  await expect(
    dialog.getByRole("checkbox", { name: "fixture/repo-1" }),
  ).toBeVisible();
  await installation.click();
  await page.getByRole("option", { name: "Account 2" }).click();
  await expect(
    dialog.getByRole("checkbox", { name: "fixture/repo-2" }),
  ).toBeVisible();
  await expect(
    dialog.getByRole("checkbox", { name: "fixture/repo-1" }),
  ).toHaveCount(0);
  await dialog
    .getByRole("textbox", { name: "Search repositories" })
    .fill("no-match");
  await expect(dialog.getByText("No repositories found")).toBeVisible();
  await dialog.getByRole("button", { name: "Change account" }).click();
  await dialog.getByRole("radio", { name: /GitHub App installation/ }).click();
  const appId = dialog.getByRole("textbox", { name: "GitHub App ID" });
  const privateKey = dialog.getByRole("textbox", { name: "App private key" });
  await appId.fill("10");
  await privateKey.fill("fixture-key");
  await dialog
    .getByRole("button", { name: "Find available GitHub access" })
    .click();
  await expect(appId).toBeDisabled();
  await expect(privateKey).toBeDisabled();
  finishBotDiscovery();
  await expect(installation).toBeEnabled();
});

test("pairs only after explicit confirmation, pauses and removes the chosen device", async ({
  page,
}) => {
  await installFixture(page, [first]);
  await page.goto("/");
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  const pair = page.getByRole("button", { name: "Pair device", exact: true });
  const dialog = page.getByRole("dialog");
  await page.evaluate(() => {
    let blocked = true;
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: (url: string) => {
          if (blocked) {
            blocked = false;
            return Promise.reject(new Error("Clipboard unavailable"));
          }
          if (url !== "chapchoo://pair/v1/fixture")
            return Promise.reject(new Error("Unexpected URL"));
          return Promise.resolve();
        },
      },
    });
  });
  for (const choice of ["Deny", "Allow"]) {
    await pair.click();
    await expect(
      dialog.getByRole("img", { name: "One-time pairing QR code" }),
    ).toBeVisible();
    await dialog.getByRole("button", { name: "Copy pairing URL" }).click();
    if (choice === "Deny") {
      await expect(
        dialog.getByLabel("Pairing URL", { exact: true }),
      ).toHaveValue("chapchoo://pair/v1/fixture");
    } else {
      await expect(
        dialog.getByRole("button", { name: "Copied" }),
      ).toBeVisible();
    }
    await page.evaluate(() => {
      sessionStorage.setItem("claim", "yes");
      window.dispatchEvent(new Event("focus"));
    });
    await expect(dialog.getByText("012345")).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: /Copy pairing URL|Copied/ }),
    ).toHaveCount(0);
    await expect(dialog.getByText(/all Agents on this Mac/)).toBeVisible();
    await dialog.getByRole("button", { name: choice, exact: true }).click();
    await expect(dialog).toHaveCount(0);
    if (choice === "Deny")
      await expect(page.getByText("Test iPhone")).toHaveCount(0);
  }
  const toggle = page.getByRole("switch", { name: "Remote access" });
  await expect(toggle).toBeChecked();
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  await expect(page.getByText("Test iPhone")).toBeVisible();
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  await dialog
    .getByRole("button", { name: "Remove device", exact: true })
    .click();
  await expect(page.getByText("Test iPhone")).toHaveCount(0);
});

test("reviews workspace changes before committing a move", async ({ page }) => {
  await installFixture(page, [first]);
  await page.goto("/");
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  const change = page.getByRole("button", { name: "Change location…" });
  await change.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText(/4 KB/)).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toBeHidden();
  await expect(
    page.getByText("/Users/fixture/.chapchoo", { exact: true }),
  ).toBeVisible();
  await change.click();
  await dialog.getByRole("button", { name: "Move workspaces" }).click();
  await expect(dialog).toBeHidden();
  await expect(
    page.getByText("/Volumes/Agent disk/Chapchoo", { exact: true }),
  ).toBeVisible();
});

test("paste adds files once and preserves the text draft", async ({ page }) => {
  await installFixture(page, [first], "standard");
  await page.goto("/");
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Atlas" })
    .click();
  const editor = page.getByRole("textbox", { name: "Message" });
  await editor.fill("Draft");
  const canceled = await editor.evaluate((node) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", "fallback");
    const paste = (): boolean =>
      !node.dispatchEvent(
        new ClipboardEvent("paste", {
          clipboardData,
          bubbles: true,
          cancelable: true,
        }),
      );
    const text = paste();
    clipboardData.items.add(
      new File(["image"], "photo.png", { type: "image/png" }),
    );
    clipboardData.items.add(
      new File(["notes"], "notes.txt", { type: "text/plain" }),
    );
    return [text, paste()];
  });
  expect(canceled).toEqual([false, true]);
  await expect(editor).toHaveText("Draft");
  await expect(editor).toBeFocused();
  await page.getByRole("button", { name: "Remove photo.png" }).click();
  await page.getByRole("button", { name: "Remove notes.txt" }).click();
  await expect(
    page.getByRole("button", { name: /Remove (photo.png|notes.txt)/ }),
  ).toHaveCount(0);
});
