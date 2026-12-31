import * as Computers from "@chapchoo/rpc-client/wire/computers";
import * as Chat from "@chapchoo/rpc-client/wire/conversations";
import { expect, test } from "@playwright/test";
import type { ClientScope } from "./clientProtocol";
import type { ServerConnection } from "./clientConnections";

interface Call {
  scope: ClientScope;
  operation: string;
  payload: number[];
}

type NotificationScope =
  | { kind: "local" }
  | { kind: "connected"; scope: Pick<ClientScope, "account" | "clientApiUrl"> };

declare global {
  interface Window {
    nativeNotificationScopes: NotificationScope[];
    publishAgentChange: (agentId: string) => void;
    callClientFixture: (call: Call) => Promise<number[] | "sign_in_required">;
    readMacAuthentications: (payload: number[]) => Promise<number[]>;
    saveMacFixture: (call: {
      scope: ClientScope;
      draft: Record<string, unknown>;
    }) => Promise<number[]>;
  }
}

function bytes(content: Uint8Array): number[] {
  return Array.from(content);
}

test("keeps remote Chat and Send receipts scoped when two accounts have identical Agent IDs", async ({
  page,
}) => {
  const endpoint = "https://fixture.example.invalid";
  const agentId = "shared-agent-id";
  const workspaceId = "shared-workspace-id";
  const conversationId = "shared-conversation-id";
  const server: ServerConnection = {
    installationAddress: endpoint,
    name: "Fixture Server",
    accounts: ["first", "second"].map((accountId) => ({
      accountId,
      email: accountId + "@example.invalid",
      clientApiUrl: endpoint,
      workspaceId,
    })),
  };
  const delivered = new Map<string, { text: string; requestId: string }>();
  const stopped = new Set<string>();
  let macConnected = false;
  let transcriptReads = 0;
  let computerReads = 0;
  let releasePreviousMessage = (): void => {};
  let previousMessageRequested = false;
  const previousMessageRead = new Promise<void>((resolve) => {
    releasePreviousMessage = resolve;
  });
  function remoteAgent(account: string): Computers.Agent {
    const mac = account === "first";
    return Computers.Agent.create({
      id: agentId,
      name: "Remote " + account,
      teamId: workspaceId,
      handle: "remote",
      paletteKey: "sage",
      profileImageId: "fixture-profile",
      profileImageAssetKey: "03-corgi",
      computer: Computers.Computer.create({
        id: "fixture-computer",
        kind: mac
          ? Computers.ComputerKind.COMPUTER_KIND_LOCAL
          : Computers.ComputerKind.COMPUTER_KIND_CLOUD,
        requestId: "fixture-power-revision",
        action: Computers.Action.ACTION_START,
        desired: mac
          ? Computers.DesiredState.DESIRED_STATE_STOPPED
          : Computers.DesiredState.DESIRED_STATE_RUNNING,
        phase: Computers.Phase.PHASE_COMPLETED,
        power: mac
          ? Computers.Power.POWER_UNKNOWN
          : stopped.has(account)
            ? Computers.Power.POWER_STOPPED
            : Computers.Power.POWER_RUNNING,
        connector:
          mac && !macConnected
            ? Computers.Connectivity.CONNECTIVITY_DISCONNECTED
            : Computers.Connectivity.CONNECTIVITY_CONNECTED,
        management: Computers.Connectivity.CONNECTIVITY_CONNECTED,
        lastKnownPower: Computers.Power.POWER_RUNNING,
        savedEnvironment: Computers.SavedEnvironment.SAVED_ENVIRONMENT_VERIFIED,
        actions: mac
          ? []
          : [
              {
                action: Computers.Action.ACTION_STOP,
                available: !stopped.has(account),
              },
              {
                action: Computers.Action.ACTION_START,
                available: stopped.has(account),
              },
            ],
      }),
    });
  }
  let resumeFirst = (): void => {};
  let expireSecond = false;
  let holdFirstRevisit = false;
  let releaseFirstRevisit = (): void => {};
  const firstRevisit = new Promise<void>((resolve) => {
    releaseFirstRevisit = resolve;
  });
  const deferred = new Promise<void>((resolve) => {
    resumeFirst = resolve;
  });
  await page.exposeFunction(
    "callClientFixture",
    async ({
      scope,
      operation,
      payload,
    }: Call): Promise<number[] | "sign_in_required"> => {
      expect(scope.account.installationAddress).toBe(endpoint);
      expect(scope.clientApiUrl).toBe(endpoint);
      expect(scope.workspaceId).toBe(workspaceId);
      const account = scope.account.accountId;
      expect(["first", "second"]).toContain(account);
      if (operation === "list_agents") {
        const request = Computers.AgentListRequest.decode(
          Uint8Array.from(payload),
        );
        expect(request.teamId).toBe(workspaceId);
        expect(request.page?.limit).toBe(20);
        return bytes(
          Computers.AgentList.encode({
            items: [remoteAgent(account)],
          }).finish(),
        );
      }
      if (operation === "get_agent_in_team") {
        computerReads++;
        if (computerReads === 1)
          throw new Error("Transient Computer read failure");
        const request = Computers.TeamAgentRequest.decode(
          Uint8Array.from(payload),
        );
        expect(request).toEqual({ teamId: workspaceId, handle: "remote" });
        return bytes(Computers.Agent.encode(remoteAgent(account)).finish());
      }
      expect(scope.agentId).toBe(agentId);
      expect(scope.agentHandle).toBe("remote");
      const message = delivered.get(account);
      switch (operation) {
        case "request_computer_lifecycle": {
          const request = Computers.LifecycleRequest.decode(
            Uint8Array.from(payload),
          );
          expect(request.agentId).toBe(agentId);
          expect(request.expectedRequestId).toBe("fixture-power-revision");
          expect(request.action).toBe(Computers.Action.ACTION_STOP);
          stopped.add(account);
          return bytes(Computers.Agent.encode(remoteAgent(account)).finish());
        }
        case "current":
          if (account === "second" && expireSecond) return "sign_in_required";
          return bytes(
            Chat.OwnerConversation.encode(
              Chat.OwnerConversation.create({
                conversation: Chat.CaptureState.create({
                  conversationId,
                  status: Chat.CaptureStatus.CAPTURE_STATUS_NOT_STARTED,
                }),
              }),
            ).finish(),
          );
        case "inputs":
          return bytes(
            Chat.RetainedInputs.encode(Chat.RetainedInputs.create()).finish(),
          );
        case "message_page": {
          transcriptReads += 1;
          if (account === "first" && holdFirstRevisit) await firstRevisit;
          const request = Chat.OwnerMessagesRequest.decode(
            Uint8Array.from(payload),
          );
          expect(request.scope?.agentId).toBe(agentId);
          const reset = request.expectedConversationId !== conversationId;
          const order =
            message?.requestId === "previous" || account === "first" ? 1n : 2n;
          const region = Chat.MessageRegion.create({
            through: request.after?.through ?? (message ? order : 0n),
            conversationId,
            reset,
            messages:
              message && order > (request.after?.order ?? 0n)
                ? [
                    Chat.MessageMetadata.create({
                      id: "message-" + order,
                      receiptOrder: order,
                      receivedAt: 1_760_000_000_000n,
                      role: Chat.MessageRole.MESSAGE_ROLE_USER,
                      totalBytes: BigInt(
                        new TextEncoder().encode(message.text).length,
                      ),
                      sourceInputRequestId: message.requestId,
                      attachments:
                        message.requestId === "previous"
                          ? [
                              {
                                id: "fixture-attachment",
                                displayName: "original.png",
                                hasSavedPreview: false,
                              },
                              {
                                id: "fixture-video",
                                displayName: "sample.WEBM",
                                hasSavedPreview: false,
                              },
                            ]
                          : [],
                    }),
                  ]
                : [],
          });
          const frames = [
            Chat.MessagePageFrame.encode({ region, body: undefined }).finish(),
          ];
          if (message?.requestId === "previous" && region.messages.length) {
            previousMessageRequested = true;
            await previousMessageRead;
          }
          if (message && region.messages.length) {
            const content = new TextEncoder().encode(message.text);
            frames.push(
              Chat.MessagePageFrame.encode({
                region: undefined,
                body: {
                  totalBytes: BigInt(content.length),
                  offset: 0,
                  content,
                },
              }).finish(),
            );
          }
          return frames.flatMap((frame) => {
            const header = new Uint8Array(4);
            new DataView(header.buffer).setUint32(0, frame.length, true);
            return [...header, ...frame];
          });
        }
        case "submit_independent_input": {
          const operation = Chat.OwnerIndependentInputPiece.decode(
            Uint8Array.from(payload),
          );
          const request = operation.piece;
          if (!request) throw new Error("Missing input piece");
          expect(request.agentId).toBe(agentId);
          expect(request.conversationId).toBe(conversationId);
          expect(request.target).toEqual({
            notStarted: {},
            snapshotId: undefined,
          });
          if (account === "first") await deferred;
          delivered.set(account, {
            requestId: request.requestId,
            text: new TextDecoder().decode(request.content),
          });
          await page.evaluate((id) => window.publishAgentChange(id), agentId);

          return bytes(
            Chat.OwnerInputProgress.encode(
              Chat.OwnerInputProgress.create({
                accepted: Chat.InputAcceptance.create({
                  id: "input",
                  conversationId,
                  requestId: request.requestId,
                }),
              }),
            ).finish(),
          );
        }
        case "input_result": {
          const request = Chat.OwnerInputResultRequest.decode(
            Uint8Array.from(payload),
          );
          return bytes(
            Chat.OwnerInputStatus.encode(
              Chat.OwnerInputStatus.create({
                acceptance:
                  message?.requestId === request.requestId
                    ? Chat.InputAcceptance.create({
                        id: "input",
                        conversationId,
                        requestId: request.requestId,
                      })
                    : undefined,
              }),
            ).finish(),
          );
        }
        case "model":
          return bytes(
            Chat.OwnerConversationModel.encode(
              Chat.OwnerConversationModel.create(),
            ).finish(),
          );
        default:
          throw new Error("Unexpected Client operation " + operation);
      }
    },
  );

  await page.addInitScript(
    ({ server, workspaceId }) => {
      let nextCallback = 0;
      const watchers = new Map<string, () => void>();
      const callbacks = new Map<number, (event: unknown) => void>();
      Object.defineProperty(window, "__TAURI_INTERNALS__", {
        value: {
          transformCallback(callback: (event: unknown) => void): number {
            callbacks.set(++nextCallback, callback);
            return nextCallback;
          },
          unregisterCallback(id: number): void {
            callbacks.delete(id);
          },
          invoke(
            command: string,
            args: Call & {
              id: string;
              action?: string;
              original?: { attachmentId: string };
              events?: { id: number };
              scopes?: NotificationScope[];
            },
          ): Promise<unknown> {
            switch (command) {
              case "desktop_chat_outbox_key":
                return Promise.resolve(
                  Array.from({ length: 32 }, (_, index) => index),
                );
              case "plugin:event|listen":
              case "plugin:event|unlisten":
                return Promise.resolve(1);
              case "desktop_remote":
                return Promise.resolve({
                  address: "https://relay.chapchoo.com",
                  configured: true,
                  devices: [],
                  enabled: false,
                  invitation: null,
                  comparison: null,
                });
              case "desktop_start":
                return Promise.resolve({ codexSource: "managed" });
              case "desktop_agents":
                return Promise.resolve([]);
              case "desktop_toolbar":
                return Promise.resolve({ center: 20, height: 40, leading: 88 });
              case "desktop_client_connections":
                return Promise.resolve([server]);
              case "desktop_notification_scopes":
                window.nativeNotificationScopes = args.scopes ?? [];
                return Promise.resolve();
              case "desktop_client_workspaces":
                return Promise.resolve([
                  { id: workspaceId, name: "Fixture Workspace" },
                ]);
              case "desktop_client_watch": {
                const emit = callbacks.get(args.events?.id ?? 0);
                let index = 0;
                window.publishAgentChange = (agentId): void =>
                  emit?.({
                    index: index++,
                    message: { scope: "agent", agentIds: [agentId] },
                  });
                emit?.({
                  index: index++,
                  message: { scope: "ready", agentIds: [] },
                });
                return new Promise<void>((resolve) => {
                  watchers.set(args.id, () => {
                    watchers.delete(args.id);
                    emit?.({ index, end: true });
                    resolve();
                  });
                });
              }
              case "desktop_client_unwatch":
                watchers.get(args.id)?.();
                return Promise.resolve();
              case "desktop_client_call":
                return window.callClientFixture(args).then((reply) =>
                  typeof reply === "string"
                    ? Promise.reject(
                        Object.assign(new Error(reply), {
                          validation: reply,
                        }),
                      )
                    : reply,
                );
              case "desktop_client_message_page":
                return window
                  .callClientFixture({ ...args, operation: "message_page" })
                  .then((reply) => {
                    if (typeof reply === "string") throw new Error(reply);
                    const bytes = Uint8Array.from(reply);
                    const lengths = new DataView(bytes.buffer);
                    let cursor = 0;
                    let index = 0;
                    const emit = callbacks.get(args.events?.id ?? 0);
                    while (cursor < bytes.length) {
                      const length = lengths.getUint32(cursor, true);
                      cursor += 4;
                      emit?.({
                        index: index++,
                        message: bytes.slice(cursor, cursor + length).buffer,
                      });
                      cursor += length;
                    }
                    emit?.({ index, end: true });
                    return { frames: index, expiresAt: Date.now() + 3600_000 };
                  });
              case "desktop_client_original":
                if (args.original?.attachmentId === "fixture-video") {
                  if (args.action !== "open")
                    return Promise.resolve({ result: "ready", bytes: 500 });
                  // One black VP9 frame, 32 by 32 pixels.
                  return Promise.resolve(
                    Uint8Array.from(
                      atob(
                        "GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQRChYECGFOAZwEAAAAAAAHMEU2bdLlNu4tTq4QVSalmU6yBbk27i1OrhBZUrmtTrIGTTbuLU6uEH0O2dVOsgdRNu4xTq4QcU7trU6yCAbrsrgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAVSalmoCrXsYMPQkBEiYQ/gAAATYCGQ2hyb21lV0GGQ2hyb21lFlSua7yuuteBAXPFh160SDCNKSiDgQFV7oEBhoVWX1ZQOeCdsIEguoEgU8CBAVWwkFWxgQFVuYECVbqBDVW7gQEfQ7Z1AQAAAAAAANrngQCgQNSh5IEAAACCSYNCUAHwAfYGOCQcGDoAACBAACLb//+3RgPmOqREhPvy9WwukaLs09fJJnVnYs85a1Dx7LwJphxz//8TIte07xnp2OylXylO52XG/3sdOFAWyGWESfL2Ikz9LgxgAAB1oeum6e6BAaXkgkmDQgAB8AH2BjgkHBg6AAAgQAAnv///bb1WZA/gBJFE6okJMnEOY0gR4zaRwP/YHHtFLXOBkjKCtosC///xIEidmzqq8NZlbM88toro6aGvvjmsGDJColB3OFbFN4o7oUQAABxTu2uNu4uzgQC3hveBAfGB1A==",
                      ),
                      (char) => char.charCodeAt(0),
                    ).buffer,
                  );
                }
                if (args.action === "open") {
                  return Promise.resolve(
                    Uint8Array.from(
                      atob(
                        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+W1gAAAABJRU5ErkJggg==",
                      ),
                      (char) => char.charCodeAt(0),
                    ).buffer,
                  );
                }
                return Promise.resolve({ result: "image", bytes: 123 });
              default:
                return Promise.reject(
                  new Error("Unexpected desktop command " + command),
                );
            }
          },
        },
      });
    },
    { server, workspaceId },
  );

  try {
    await page.clock.install();
    await page.goto("/");
    const notificationScopes = (): Promise<NotificationScope[]> =>
      page.evaluate(() => window.nativeNotificationScopes);
    const localNotifications = { kind: "local" };
    const accountAlerts = (accountId: string): NotificationScope => ({
      kind: "connected",
      scope: {
        account: { installationAddress: endpoint, accountId },
        clientApiUrl: endpoint,
      },
    });
    const allScopes = [
      localNotifications,
      accountAlerts("first"),
      accountAlerts("second"),
    ];
    await expect.poll(notificationScopes).toEqual(allScopes);
    const title = page.locator("#desktop-window-title");
    await expect(title).toHaveText("Agents");
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await expect(title).toHaveText("Settings");
    const sidebarToggle = page.getByRole("button", { name: "Hide sidebar" });
    const toggle = await sidebarToggle.boundingBox();
    if (!toggle) throw new Error("The sidebar toggle is missing");
    await page
      .getByRole("main", { name: "Settings" })
      .getByRole("button", { name: "Add server", exact: true })
      .click();
    const dialog = page.getByRole("dialog", { name: "Add server" });
    await expect(dialog).toBeVisible();
    // A click on the title bar belongs to the backdrop while the dialog is open.
    await page.mouse.click(
      toggle.x + toggle.width / 2,
      toggle.y + toggle.height / 2,
    );
    await expect(dialog).toBeHidden();
    await expect(sidebarToggle).toHaveAttribute("aria-expanded", "true");
    await expect(title).toHaveText("Settings");
    const rail = page.getByRole("navigation", { name: "Server accounts" });
    await rail
      .getByRole("button", { name: "Fixture Server · first@example.invalid" })
      .click();
    await page
      .getByRole("navigation", { name: "Agents on Fixture Server" })
      .getByRole("button", { name: "Remote first" })
      .click();
    const editor = page.getByRole("textbox", { name: "Message" });
    const portrait = page.getByRole("button", {
      name: "Activity: Remote first",
    });
    const indicator = page.getByRole("button", {
      name: "Remote first · Mac is offline · Activity",
      exact: true,
    });
    await expect(indicator).toBeVisible();
    await expect(title).toHaveText("Remote first");
    const centeredProfile = async (): Promise<boolean> => {
      const main = await page
        .getByRole("main", { name: "Remote first" })
        .boundingBox();
      const avatar = await portrait.boundingBox();
      const pill = await page
        .getByRole("button", { name: /^Remote first · .*Activity$/ })
        .boundingBox();
      if (!main || !avatar || !pill) return false;
      const center = main.x + main.width / 2;
      return (
        Math.abs(avatar.x + avatar.width / 2 - center) < 1 &&
        Math.abs(pill.x + pill.width / 2 - center) < 1 &&
        avatar.y + avatar.height <= pill.y + 2
      );
    };
    await expect.poll(centeredProfile).toBe(true);
    await editor.fill("First account only");
    const send = page.getByRole("button", { name: "Send" });
    await expect(send).toBeDisabled();
    await editor.press("Enter");
    await expect(editor).toHaveText("First account only");
    expect(delivered.has("first")).toBe(false);
    expect(transcriptReads).toBeGreaterThan(0);
    // No changes arrive after the first failed Computer read.
    await expect.poll(() => computerReads).toBeGreaterThanOrEqual(2);
    const recovered = computerReads;
    const baseline = transcriptReads;
    await page.clock.fastForward(20_000);
    await expect(editor).toHaveText("First account only");
    expect(transcriptReads).toBe(baseline);
    expect(computerReads).toBe(recovered);
    macConnected = true;
    await page.evaluate((id) => window.publishAgentChange(id), agentId);
    await expect(send).toBeEnabled();
    await editor.press("Enter");
    const sending = page
      .getByRole("log")
      .locator('[data-input-state="sending"] [data-user-bubble]');
    await expect(sending).toContainText("First account only");
    await expect(sending).toHaveCSS("opacity", "0.6");
    await expect(editor).toHaveText("");
    expect(delivered.has("first")).toBe(false);
    await rail
      .getByRole("button", { name: "Fixture Server · first@example.invalid" })
      .click();
    await expect(sending).toBeVisible();
    resumeFirst();
    await expect
      .poll(() => delivered.get("first")?.text)
      .toBe("First account only");
    const firstAgentNav = page.getByRole("navigation", {
      name: "Agents on Fixture Server",
    });
    const log = page.getByRole("log");
    await expect(
      log.getByText("First account only", { exact: true }),
    ).toBeVisible();
    await expect(sending).toHaveCount(0);
    await expect(
      log.getByText("First account only", { exact: true }),
    ).toHaveCount(1);
    holdFirstRevisit = true;
    await firstAgentNav.getByRole("button", { name: "All Agents" }).click();
    await firstAgentNav.getByRole("button", { name: "Remote first" }).click();
    await expect(
      log.getByText("First account only", { exact: true }),
    ).toBeVisible();
    await expect(log.getByText("Loading conversation…")).toHaveCount(0);
    releaseFirstRevisit();

    await sidebarToggle.click();
    const showSidebar = page.getByRole("button", { name: "Show sidebar" });
    await expect(showSidebar).toBeVisible();
    await expect.poll(centeredProfile).toBe(true);
    await rail.getByRole("button", { name: "Add server", exact: true }).click();
    await expect(dialog).toBeVisible();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(
      page.getByRole("button", { name: "Show sidebar" }),
    ).toBeVisible();
    const secondAccount = rail.getByRole("button", {
      name: "Fixture Server · second@example.invalid",
    });
    const secondAccountTooltip = page.getByRole("tooltip", {
      name: "Fixture Server · second@example.invalid",
      exact: true,
    });
    await expect(secondAccount.getByText("FS", { exact: true })).toBeVisible();
    await secondAccount.hover();
    await expect(secondAccountTooltip).toBeVisible();
    await page.mouse.move(0, 0);
    await expect(secondAccountTooltip).toBeHidden();
    await rail
      .getByRole("button", { name: "Fixture Server · first@example.invalid" })
      .focus();
    await page.keyboard.press("Tab");
    await expect(secondAccount).toBeFocused();
    await expect(secondAccountTooltip).toBeVisible();
    delivered.set("second", {
      text: "Previous conversation",
      requestId: "previous",
    });
    await secondAccount.click();
    await expect(secondAccount).toHaveAttribute("aria-current", "true");
    await expect.poll(notificationScopes).toEqual(allScopes);
    await page.getByRole("button", { name: "Show sidebar" }).click();
    await page
      .getByRole("navigation", { name: "Agents on Fixture Server" })
      .getByRole("button", { name: "Remote second" })
      .click();
    await expect(editor).toHaveText("");
    await expect(page.getByText("First account only")).toHaveCount(0);
    await expect.poll(() => previousMessageRequested).toBe(true);
    await expect(page.getByRole("log").getByRole("status")).toHaveText(
      "Loading conversation…",
    );
    releasePreviousMessage();
    await expect(
      page.getByText("Previous conversation", { exact: true }),
    ).toBeVisible();
    await page.getByRole("button", { name: "original.png" }).click();
    const attachment = page.getByRole("dialog", { name: "Attachments" });
    await expect(
      attachment.getByRole("button", { name: "Open original" }),
    ).toBeEnabled();
    await attachment.getByRole("button", { name: "Open original" }).click();
    const imageDialog = page.getByRole("dialog", { name: "original.png" });
    await expect(page.locator('[role="dialog"]:visible')).toHaveCount(1);
    await expect(
      imageDialog.getByRole("img", { name: "original.png" }),
    ).toBeVisible();
    await expect
      .poll(() =>
        imageDialog
          .getByRole("img", { name: "original.png" })
          .evaluate((image: HTMLImageElement) => image.naturalWidth),
      )
      .toBeGreaterThan(0);
    const startComputer = page.locator("main").getByRole("button", {
      name: "Start",
      exact: true,
      includeHidden: true,
    });
    stopped.add("second");
    await page.evaluate((id) => window.publishAgentChange(id), agentId);
    await expect(startComputer).toBeVisible();
    await imageDialog.getByRole("button", { name: "Zoom in" }).click();
    await expect(imageDialog.getByText("150%")).toBeVisible();
    stopped.delete("second");
    await page.evaluate((id) => window.publishAgentChange(id), agentId);
    await expect(startComputer).toHaveCount(0);
    await expect
      .poll(() =>
        imageDialog
          .getByRole("region")
          .evaluate(
            (element) =>
              element.scrollWidth > element.clientWidth &&
              element.scrollHeight > element.clientHeight,
          ),
      )
      .toBe(true);
    await page.keyboard.press("Escape");
    await expect(imageDialog).toBeHidden();
    await expect(attachment).toBeVisible();
    await attachment.getByRole("button", { name: "Next file" }).click();
    const video = attachment.locator("video");
    await expect(video).toHaveAttribute("controls", "");
    await expect
      .poll(() => video.evaluate((node: HTMLVideoElement) => node.videoWidth))
      .toBeGreaterThan(0);
    await expect(
      attachment.getByRole("button", { name: "Download" }),
    ).toBeEnabled();
    await attachment.getByRole("button", { name: "Previous file" }).click();
    await expect(video).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(attachment).toBeHidden();
    await rail
      .getByRole("button", { name: "Fixture Server · first@example.invalid" })
      .click();
    await expect(
      log.getByText("First account only", { exact: true }),
    ).toBeVisible();
    await expect(
      log.getByText("Previous conversation", { exact: true }),
    ).toHaveCount(0);
    await secondAccount.click();
    await expect(
      log.getByText("Previous conversation", { exact: true }),
    ).toBeVisible();
    await editor.fill("Second account only");
    await editor.press("Enter");
    await expect(
      log.getByText("Second account only", { exact: true }),
    ).toBeVisible();
    await expect(editor).toHaveText("");
    await expect(page.getByText("First account only")).toHaveCount(0);
    await expect
      .poll(() => delivered.get("second")?.text)
      .toBe("Second account only");

    await page.getByRole("button", { name: "Activity: Remote second" }).click();
    await page.getByRole("button", { name: "Stop", exact: true }).click();
    expect(stopped.size).toBe(0);
    await page
      .getByRole("dialog", { name: "Stop" })
      .getByRole("button", { name: "Confirm" })
      .click();
    await expect.poll(() => [...stopped]).toEqual(["second"]);
    expireSecond = true;
    await page.evaluate((id) => window.publishAgentChange(id), agentId);
    await expect(
      page.getByRole("button", { name: "Sign in again" }),
    ).toBeVisible();
    await expect(secondAccount).toHaveAccessibleDescription("Sign-in required");
    await expect
      .poll(notificationScopes)
      .toEqual([localNotifications, accountAlerts("first")]);
    await expect(page.getByText("Second account only")).toHaveCount(0);
    await expect(title).toHaveText("Workspace");
    await rail.getByRole("button", { name: "This Mac" }).click();
    await expect(title).toHaveText("Agents");
    await expect(
      page.getByRole("heading", { name: "Create your first Agent" }),
    ).toBeVisible();
    await expect(page.getByText("Second account only")).toHaveCount(0);
  } finally {
    releaseFirstRevisit();
    releasePreviousMessage();
    resumeFirst();
  }
});

test("offers This Mac in the shared wizard and creates a server Agent only on save", async ({
  page,
}) => {
  const address = "https://mac-host.example.invalid";
  const workspace = "mac-workspace";
  const account = { installationAddress: address, accountId: "mac-owner" };
  const saved: Array<{ scope: ClientScope; draft: Record<string, unknown> }> =
    [];
  const response = (value: Uint8Array): number[] => Array.from(value);
  const agent = Computers.Agent.create({
    id: "fixture-mac-agent",
    teamId: workspace,
    name: "Mac Agent",
    handle: "mac-agent",
    paletteKey: "sage",
    profileImageId: "fixture-profile",
    profileImageAssetKey: "03-corgi",
  });
  await page.exposeFunction(
    "saveMacFixture",
    (call: (typeof saved)[number]) => {
      saved.push(call);
      return response(Computers.Agent.encode(agent).finish());
    },
  );
  const { AuthenticationList, Kind, ListRequest } =
    await import("@chapchoo/rpc-client/wire/authentication");
  await page.exposeFunction("readMacAuthentications", (payload: number[]) => {
    const { scope } = ListRequest.decode(Uint8Array.from(payload));
    return response(
      AuthenticationList.encode(
        AuthenticationList.create({
          items: scope?.personal
            ? [
                {
                  id: "fixture-model",
                  name: "Fixture ChatGPT",
                  kind: Kind.KIND_CHATGPT,
                },
              ]
            : [],
        }),
      ).finish(),
    );
  });
  await page.addInitScript(
    ({ address, workspace, account, replies }) => {
      type Args = {
        operation?: keyof typeof replies | "list_authentications";
        scope: ClientScope;
        draft: Record<string, unknown>;
        payload: number[];
      };
      Object.defineProperty(window, "__TAURI_INTERNALS__", {
        value: {
          invoke(command: string, args: Args): Promise<unknown> {
            switch (command) {
              case "desktop_chat_outbox_key":
                return Promise.resolve(
                  Array.from({ length: 32 }, (_, index) => index),
                );
              case "plugin:event|listen":
              case "plugin:event|unlisten":
                return Promise.resolve(1);
              case "desktop_remote":
                return Promise.resolve({
                  address: "https://relay.chapchoo.com",
                  configured: true,
                  devices: [],
                  enabled: false,
                  invitation: null,
                  comparison: null,
                });
              case "desktop_start":
                return Promise.resolve({ codexSource: "managed" });
              case "desktop_agents":
                return Promise.resolve([]);
              case "desktop_toolbar":
                return Promise.resolve({ center: 20, height: 40, leading: 88 });
              case "desktop_client_connections":
                return Promise.resolve([
                  {
                    installationAddress: address,
                    name: "Mac fixture",
                    accounts: [
                      {
                        accountId: account.accountId,
                        email: "mac-owner@example.invalid",
                        clientApiUrl: address,
                        workspaceId: workspace,
                      },
                    ],
                  },
                ]);
              case "desktop_client_workspaces":
                return Promise.resolve([
                  { id: workspace, name: "Mac workspace" },
                ]);
              case "desktop_mac_host_available":
                return Promise.resolve(true);
              case "desktop_create_mac_agent":
                return window.saveMacFixture(args);
              case "desktop_client_call":
                if (args.operation === "list_authentications")
                  return window.readMacAuthentications(args.payload);
                return args.operation && Object.hasOwn(replies, args.operation)
                  ? Promise.resolve(replies[args.operation])
                  : Promise.reject(
                      new Error(
                        "Unexpected Client operation " + args.operation,
                      ),
                    );
              default:
                return Promise.reject(
                  new Error("Unexpected command " + command),
                );
            }
          },
        },
      });
    },
    {
      address,
      workspace,
      account,
      replies: {
        list_agents: response(
          Computers.AgentList.encode({ items: [] }).finish(),
        ),
        list_profiles: response(
          Computers.AgentProfileImages.encode({
            items: [
              {
                id: "fixture-profile",
                internalName: "Corgi",
                assetKey: "03-corgi",
              },
            ],
          }).finish(),
        ),
        list_environments: response(
          Computers.ProviderChoices.encode({
            items: [
              {
                id: "fixture-provider",
                name: "Fixture Cloud",
                kind: Computers.ProviderKind.PROVIDER_KIND_DOCKER,
              },
            ],
          }).finish(),
        ),
        check_agent_handle: response(
          Computers.HandleAvailability.encode({ available: true }).finish(),
        ),
      },
    },
  );

  await page.goto("/");
  await page
    .getByRole("button", { name: "Mac fixture · mac-owner@example.invalid" })
    .click();
  const newAgent = page.getByRole("button", { name: "New Agent", exact: true });
  await newAgent.click();
  const environment = page.getByRole("radiogroup", {
    name: "Execution environment",
  });
  const mac = environment.getByRole("radio", { name: "Use this Mac" });
  await expect(
    environment.getByRole("radio", { name: "Fixture Cloud" }),
  ).toBeVisible();
  await mac.click();
  await expect(mac).toHaveAttribute("aria-checked", "true");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(newAgent).toBeVisible();
  expect(saved).toEqual([]);

  await newAgent.click();
  await mac.click();
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  await page
    .getByRole("textbox", { name: "Name", exact: true })
    .fill("Mac Agent");
  await page
    .getByRole("textbox", { name: "Handle", exact: true })
    .fill("mac-agent");
  const create = page.getByRole("button", {
    name: "Create Agent",
    exact: true,
  });
  await expect(create).toBeEnabled();
  expect(saved).toEqual([]);
  await create.click();
  await expect.poll(() => saved.length).toBe(1);
  expect(saved[0]).toEqual({
    scope: {
      account,
      clientApiUrl: address,
      workspaceId: workspace,
    },
    draft: {
      requestId: expect.any(String),
      name: "Mac Agent",
      handle: "mac-agent",
      imageId: "fixture-profile",
      paletteKey: expect.any(String),
      authenticationId: "fixture-model",
    },
  });
});

test("reconciles a new arrival beyond the bounded catch-up window", async () => {
  const { MessageReadSession } =
    await import("@chapchoo/chat/containers/useMessageReader");
  const initial = {
    agentId: "fixture",
    conversationId: "one",
    through: 0n,
    messages: [],
    renderedAt: Date.now(),
    window: { type: "latest" as const },
  };
  const session = new MessageReadSession(initial, false, false);
  const windows: unknown[] = [];
  const disconnect = session.connect(
    ({ window }) => {
      windows.push(window);
      const order = BigInt(windows.length);
      // One wakeup occurs while the first page is still in flight. Its
      // second page must finish the old snapshot before probing for receipt 3.
      if (order === 1n) session.getSnapshot().refresh();
      return Promise.resolve({
        ...initial,
        window,
        through: order === 1n ? 2n : order,
        next: order === 1n ? { order, through: 2n } : undefined,
        messages: [
          {
            id: String(order),
            role: "user" as const,
            text: String(order),
            order,
            receivedAt: order,
          },
        ],
      });
    },
    undefined,
    false,
  );
  try {
    session.getSnapshot().refresh();
    await expect
      .poll(() => session.getSnapshot().region.messages.map(({ text }) => text))
      .toEqual(["1", "2", "3"]);
    expect(windows).toEqual([
      { type: "after", order: 0n, through: undefined },
      { type: "after", order: 1n, through: 2n },
      { type: "after", order: 2n, through: undefined },
    ]);
  } finally {
    disconnect();
  }
});

test("fetches a new arrival reported while opening the unread window", async () => {
  const { MessageReadSession } =
    await import("@chapchoo/chat/containers/useMessageReader");
  const initial = {
    agentId: "fixture",
    conversationId: "one",
    through: 1n,
    messages: [],
    renderedAt: Date.now(),
    window: { type: "latest" as const },
  };
  const session = new MessageReadSession(initial, false, false);
  const windows: unknown[] = [];
  const disconnect = session.connect(
    ({ window }) => {
      windows.push(window);
      const order = BigInt(windows.length) + 2n;
      if (order === 3n) session.getSnapshot().refresh();
      return Promise.resolve({
        ...initial,
        window,
        through: order,
        messages: [
          {
            id: String(order),
            role: "agent" as const,
            text: String(order),
            order,
            receivedAt: order,
          },
        ],
      });
    },
    undefined,
    false,
  );
  try {
    session.getSnapshot().openFrom({ order: 3n, receiptId: "3" });
    await expect
      .poll(() => session.getSnapshot().region.messages.map(({ id }) => id))
      .toEqual(["3", "4"]);
    expect(windows).toEqual([
      { type: "after", order: 2n },
      { type: "after", order: 3n, through: undefined },
    ]);
  } finally {
    disconnect();
  }
});
