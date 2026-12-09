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

declare global {
  interface Window {
    callClientFixture: (call: Call) => Promise<number[] | "sign_in_required">;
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
  let resumeFirst = (): void => {};
  let expireSecond = false;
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
            items: [
              Computers.Agent.create({
                id: agentId,
                name: "Remote " + account,
                teamId: workspaceId,
                handle: "remote",
                paletteKey: "sage",
                profileImageAssetKey: "03-corgi",
              }),
            ],
          }).finish(),
        );
      }
      expect(scope.agentId).toBe(agentId);
      expect(scope.agentHandle).toBe("remote");
      const message = delivered.get(account);
      switch (operation) {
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
        case "messages": {
          const request = Chat.OwnerMessagesRequest.decode(
            Uint8Array.from(payload),
          );
          expect(request.scope).toEqual({ agentId, conversationId });
          return bytes(
            Chat.MessageRegion.encode({
              through: message ? 1n : 0n,
              messages: message
                ? [
                    Chat.MessageMetadata.create({
                      id: "message",
                      receiptOrder: 1n,
                      receivedAt: 1_760_000_000_000n,
                      role: Chat.MessageRole.MESSAGE_ROLE_USER,
                      totalBytes: BigInt(
                        new TextEncoder().encode(message.text).length,
                      ),
                      sourceInputRequestId: message.requestId,
                    }),
                  ]
                : [],
            }).finish(),
          );
        }
        case "read_message": {
          if (!message) throw new Error("No message for this account");
          const request = Chat.OwnerMessageRead.decode(
            Uint8Array.from(payload),
          );
          expect(request.scope).toEqual({ agentId, conversationId });
          const content = new TextEncoder().encode(message.text);
          return bytes(
            Chat.FieldChunk.encode({
              totalBytes: BigInt(content.length),
              offset: request.offset,
              content: content.subarray(request.offset),
            }).finish(),
          );
        }
        case "submit_input": {
          const request = Chat.OwnerInputPiece.decode(Uint8Array.from(payload));
          expect(request.agentId).toBe(agentId);
          expect(request.conversationId).toBe(conversationId);
          expect(request.target).toEqual({
            notStarted: {},
            snapshotId: undefined,
          });
          delivered.set(account, {
            requestId: request.requestId,
            text: new TextDecoder().decode(request.content),
          });
          if (account === "first") await deferred;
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
      Object.defineProperty(window, "__TAURI_INTERNALS__", {
        value: {
          invoke(command: string, args: Call): Promise<unknown> {
            switch (command) {
              case "desktop_start":
                return Promise.resolve({ codexSource: "managed" });
              case "desktop_agents":
                return Promise.resolve([]);
              case "desktop_toolbar":
                return Promise.resolve({ center: 22, height: 44, leading: 88 });
              case "desktop_client_connections":
                return Promise.resolve([server]);
              case "desktop_client_workspaces":
                return Promise.resolve([
                  { id: workspaceId, name: "Fixture Workspace" },
                ]);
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
    await page.goto("/");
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
    await expect(title).toHaveText("Remote first");
    const editor = page.getByRole("textbox", { name: "Message" });
    await editor.fill("First account only");
    await editor.press("Enter");
    await expect
      .poll(() => delivered.get("first")?.text)
      .toBe("First account only");

    await sidebarToggle.click();
    await rail.getByRole("button", { name: "Add server", exact: true }).click();
    await expect(dialog).toBeVisible();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(
      page.getByRole("button", { name: "Show sidebar" }),
    ).toBeVisible();
    const secondAccount = rail.getByRole("button", {
      name: "Fixture Server · second@example.invalid",
    });
    await expect(secondAccount.getByText("FS", { exact: true })).toBeVisible();
    await secondAccount.hover();
    await expect(page.getByRole("tooltip")).toHaveText(
      "Fixture Server · second@example.invalid",
    );
    await page.mouse.move(0, 0);
    await expect(page.getByRole("tooltip")).toBeHidden();
    await rail
      .getByRole("button", { name: "Fixture Server · first@example.invalid" })
      .focus();
    await page.keyboard.press("Tab");
    await expect(secondAccount).toBeFocused();
    await expect(page.getByRole("tooltip")).toHaveText(
      "Fixture Server · second@example.invalid",
    );
    await secondAccount.click();
    await expect(secondAccount).toHaveAttribute("aria-current", "true");
    await page.getByRole("button", { name: "Show sidebar" }).click();
    await page
      .getByRole("navigation", { name: "Agents on Fixture Server" })
      .getByRole("button", { name: "Remote second" })
      .click();
    await expect(editor).toHaveText("");
    await expect(page.getByText("First account only")).toHaveCount(0);
    resumeFirst();
    await editor.fill("Second account only");
    await editor.press("Enter");
    await expect(
      page.getByText("Second account only", { exact: true }),
    ).toBeVisible();
    await expect(page.getByText("First account only")).toHaveCount(0);
    expect(delivered.get("second")?.text).toBe("Second account only");
    expireSecond = true;
    await expect(
      page.getByRole("button", { name: "Sign in again" }),
    ).toBeVisible();
    await expect(secondAccount).toHaveAccessibleDescription("Sign-in required");
    await expect(page.getByText("Second account only")).toHaveCount(0);
    await expect(title).toHaveText("Workspace");
    await rail.getByRole("button", { name: "This Mac" }).click();
    await expect(title).toHaveText("Agents");
    await expect(
      page.getByRole("heading", { name: "Create your first Agent" }),
    ).toBeVisible();
    await expect(page.getByText("Second account only")).toHaveCount(0);
  } finally {
    resumeFirst();
  }
});
