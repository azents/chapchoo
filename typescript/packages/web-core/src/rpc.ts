import {
  AuthenticationClient,
  ChangeScope,
  ClientChangesClient,
  type ClientChange,
  PersonalPreferencesClient,
  AccountLifecycleClient,
  TeamManagementClient,
  InvitationManagementClient,
  InstallationClient,
  AccountGrantsClient,
  DisplayDefaultsClient,
  AdminWorkspacesClient,
} from "@chapchoo/rpc-client/accounts";
import { Metadata, credentials, status } from "@grpc/grpc-js";
import { AuthenticationsClient } from "@chapchoo/rpc-client/authentication";
import {
  ChatAttachmentUploadClient,
  ConversationsClient,
} from "@chapchoo/rpc-client/conversations";
import {
  AgentsClient,
  ComputersClient,
  ProviderCatalogClient,
  ProviderInventoryClient,
} from "@chapchoo/rpc-client/computers";
import type {
  CallOptions,
  ClientUnaryCall,
  ClientWritableStream,
  requestCallback,
} from "@grpc/grpc-js";
import type {
  ChatOriginalChunk,
  ChatOriginalRequest,
  ChatUploadFrame,
  ChatUploadHeader,
  ChatUploadReceipt,
  MessagePageFrame,
  OwnerMessagesRequest,
} from "@chapchoo/rpc-client/conversations";
import type { WebConfig } from "./config.js";
import { RpcFailure, rpcFailure } from "./errors.js";

export async function readMessagePage(
  client: ConversationsClient,
  request: OwnerMessagesRequest,
  token: string | null,
  receive: (frame: MessagePageFrame) => void,
): Promise<void> {
  const metadata = new Metadata();
  if (token) metadata.set("authorization", `Bearer ${token}`);
  const upstream = client.readMessagePage(request, metadata, {
    deadline: Date.now() + 15_000,
  });
  const frames: AsyncIterable<MessagePageFrame, void, unknown> = upstream;
  try {
    for await (const frame of frames) receive(frame);
  } catch (error) {
    upstream.cancel();
    throw rpcFailure(error);
  }
}

export async function openChatOriginal(
  client: ChatAttachmentUploadClient,
  request: ChatOriginalRequest,
  token: string,
  signal: AbortSignal,
): Promise<{
  first: ChatOriginalChunk;
  body: ReadableStream<Uint8Array> | null;
}> {
  const metadata = new Metadata();
  metadata.set("authorization", `Bearer ${token}`);
  const upstream = client.readOriginal(request, metadata, {
    deadline: Date.now() + 120_000,
  });
  const frames: AsyncIterable<ChatOriginalChunk, void, unknown> = upstream;
  const iterator = frames[Symbol.asyncIterator]();
  const cancel = () => upstream.cancel();
  const cleanup = () => signal.removeEventListener("abort", cancel);
  signal.addEventListener("abort", cancel, { once: true });
  if (signal.aborted) {
    cancel();
  }
  try {
    const result = await iterator.next();
    if (result.done || result.value.offset !== 0n) {
      throw new Error("Original response is incomplete");
    }
    const first = result.value;
    if (request.probe || first.confirmedMissing) {
      if (!(await iterator.next()).done) {
        throw new Error("Unexpected probe data");
      }
      cleanup();
      return { first, body: null };
    }
    let pending: ChatOriginalChunk | undefined = first;
    let offset = 0n;
    const body = new ReadableStream<Uint8Array>({
      async pull(controller) {
        try {
          const frame = pending ?? (await iterator.next()).value;
          pending = void 0;
          if (!frame) {
            if (offset !== first.sizeBytes) {
              throw new Error("Original response ended early");
            }
            cleanup();
            controller.close();
            return;
          }
          if (frame.offset !== offset || frame.sizeBytes !== first.sizeBytes) {
            throw new Error("Original response changed");
          }
          offset += BigInt(frame.content.byteLength);
          if (offset > first.sizeBytes) {
            throw new Error("Original response exceeded its declared size");
          }
          if (frame.content.byteLength > 0) {
            controller.enqueue(frame.content);
          } else {
            if (first.sizeBytes !== 0n || !(await iterator.next()).done) {
              throw new Error("Unexpected empty original frame");
            }
            cleanup();
            controller.close();
          }
        } catch (error) {
          cleanup();
          cancel();
          controller.error(rpcFailure(error));
        }
      },
      cancel() {
        cleanup();
        cancel();
      },
    });
    return { first, body };
  } catch (error) {
    cleanup();
    cancel();
    throw rpcFailure(error);
  }
}

export function watchChanges(
  client: ClientChangesClient,
  token: string,
  signal: AbortSignal,
): ReadableStream<Uint8Array> {
  const metadata = new Metadata();
  metadata.set("authorization", `Bearer ${token}`);
  const upstream = client.watch({}, metadata);
  // The request can abort before the first pull or while the queue is full.
  // Observe errors immediately. The iterator still terminates the response.
  upstream.on("error", () => undefined);
  const frames: AsyncIterable<ClientChange, void, unknown> = upstream;
  const iterator = frames[Symbol.asyncIterator]();
  const encoder = new TextEncoder();
  const cancel = (): void => {
    signal.removeEventListener("abort", cancel);
    upstream.cancel();
  };
  signal.addEventListener("abort", cancel, { once: true });
  const scopes: Partial<Record<ChangeScope, string>> = {
    [ChangeScope.CHANGE_SCOPE_READY]: "ready",
    [ChangeScope.CHANGE_SCOPE_ACCOUNT]: "account",
    [ChangeScope.CHANGE_SCOPE_AGENT]: "agent",
    [ChangeScope.CHANGE_SCOPE_CHAT]: "chat",
    [ChangeScope.CHANGE_SCOPE_CATALOG]: "catalog",
  };
  return new ReadableStream({
    async pull(controller) {
      try {
        if (signal.aborted) throw new Error("Disconnected");
        const frame = await iterator.next();
        if (frame.done) {
          cancel();
          controller.close();
          return;
        }
        const { scope, agentIds } = frame.value;
        const kind = scopes[scope];
        if (
          !kind ||
          agentIds.length > 256 ||
          agentIds.some((id) => !id || id.length > 128)
        )
          throw new Error("Invalid change");
        controller.enqueue(
          encoder.encode(JSON.stringify({ scope: kind, agentIds }) + "\n"),
        );
      } catch {
        cancel();
        controller.close();
      }
    },
    cancel,
  });
}

export interface BackendClients {
  changes: ClientChangesClient;
  conversations: ConversationsClient;
  chatAttachments: ChatAttachmentUploadClient;
  agents: AgentsClient;
  computers: ComputersClient;
  providerCatalog: ProviderCatalogClient;
  providerInventory: ProviderInventoryClient;
  authentication: AuthenticationClient;
  authentications: AuthenticationsClient;
  personalPreferences: PersonalPreferencesClient;
  accountLifecycle: AccountLifecycleClient;
  teams: TeamManagementClient;
  invitations: InvitationManagementClient;
  installation: InstallationClient;
  accountGrants: AccountGrantsClient;
  displayDefaults: DisplayDefaultsClient;
  adminWorkspaces: AdminWorkspacesClient;
  close(): void;
}

export function createBackend(config: WebConfig): BackendClients {
  const endpoint = new URL(config.backendUrl);
  const security =
    endpoint.protocol === "https:"
      ? credentials.createSsl()
      : credentials.createInsecure();
  const options = {
    "grpc.enable_retries": 0,
    "grpc.max_receive_message_length": 4 * 1024 * 1024,
  };
  const changes = new ClientChangesClient(endpoint.host, security, options);
  const authentication = new AuthenticationClient(
    endpoint.host,
    security,
    options,
  );
  const agents = new AgentsClient(endpoint.host, security, options);
  const conversations = new ConversationsClient(endpoint.host, security, {
    ...options,
    "grpc.max_receive_message_length": 16 * 1024 * 1024,
  });
  const chatAttachments = new ChatAttachmentUploadClient(
    endpoint.host,
    security,
    options,
  );
  const authentications = new AuthenticationsClient(
    endpoint.host,
    security,
    options,
  );
  const computers = new ComputersClient(endpoint.host, security, options);
  const providerCatalog = new ProviderCatalogClient(
    endpoint.host,
    security,
    options,
  );
  const providerInventory = new ProviderInventoryClient(
    endpoint.host,
    security,
    options,
  );
  const personalPreferences = new PersonalPreferencesClient(
    endpoint.host,
    security,
    options,
  );
  const accountLifecycle = new AccountLifecycleClient(
    endpoint.host,
    security,
    options,
  );
  const teams = new TeamManagementClient(endpoint.host, security, options);
  const adminWorkspaces = new AdminWorkspacesClient(
    endpoint.host,
    security,
    options,
  );
  const invitations = new InvitationManagementClient(
    endpoint.host,
    security,
    options,
  );
  const installation = new InstallationClient(endpoint.host, security, options);
  const accountGrants = new AccountGrantsClient(
    endpoint.host,
    security,
    options,
  );
  const displayDefaults = new DisplayDefaultsClient(
    endpoint.host,
    security,
    options,
  );
  return {
    conversations,
    changes,
    chatAttachments,
    agents,
    computers,
    providerCatalog,
    providerInventory,
    authentication,
    authentications,
    personalPreferences,
    accountLifecycle,
    teams,
    adminWorkspaces,
    invitations,
    installation,
    accountGrants,
    displayDefaults,
    close(): void {
      conversations.close();
      changes.close();
      chatAttachments.close();
      agents.close();
      computers.close();
      providerCatalog.close();
      providerInventory.close();
      authentication.close();
      authentications.close();
      personalPreferences.close();
      accountLifecycle.close();
      teams.close();
      adminWorkspaces.close();
      invitations.close();
      installation.close();
      accountGrants.close();
      displayDefaults.close();
    },
  };
}

export type UnaryCall<Input, Output> = (
  request: Input,
  metadata: Metadata,
  options: CallOptions,
  callback: requestCallback<Output>,
) => ClientUnaryCall;

export function call<Input, Output>(
  method: UnaryCall<Input, Output>,
  request: Input,
  token: string | null = null,
): Promise<Output> {
  return new Promise((resolve, reject) => {
    const metadata = new Metadata();
    if (token != null) {
      metadata.set("authorization", `Bearer ${token}`);
    }
    // Service-config retries are disabled on the channel. Each request has its
    // own finite deadline, fresh metadata and no automatic mutation replay.
    method(
      request,
      metadata,
      { deadline: Date.now() + 15_000 },
      (error, response) => {
        if (error != null) {
          reject(rpcFailure(error));
        } else if (response == null) {
          reject(rpcFailure(new Error("Missing RPC response")));
        } else {
          resolve(response);
        }
      },
    );
  });
}
// Web bridge: a single bounded client stream with backpressure, never a retry.
export async function uploadChatAttachment(
  client: ChatAttachmentUploadClient,
  header: ChatUploadHeader,
  body: ReadableStream<Uint8Array>,
  token: string,
  signal: AbortSignal,
): Promise<ChatUploadReceipt> {
  const reader = body.getReader();
  const metadata = new Metadata();
  metadata.set("authorization", `Bearer ${token}`);
  let rejectReceipt: (error: unknown) => void = () => {};
  let stream: ClientWritableStream<ChatUploadFrame> | undefined;
  const receipt = new Promise<ChatUploadReceipt>((resolve, reject) => {
    rejectReceipt = reject;
    stream = client.upload(
      metadata,
      { deadline: Date.now() + 120_000 },
      (error, value) => {
        if (error != null || value == null) {
          reject(rpcFailure(error));
        } else {
          resolve(value);
        }
      },
    );
    stream.on("error", (error) => reject(rpcFailure(error)));
  });
  const cancel = () => rejectReceipt(new RpcFailure(status.CANCELLED, null));
  const pump = async (sink: ClientWritableStream<ChatUploadFrame>) => {
    const write = (frame: ChatUploadFrame) =>
      new Promise<void>((resolve, reject) => {
        sink.write(frame, (error: Error | null | undefined) => {
          if (error) {
            reject(error);
          } else {
            resolve();
          }
        });
      });
    await write({ header });
    let size = 0n;
    for (;;) {
      const { value, done } = await reader.read();
      if (done) {
        break;
      }
      size += BigInt(value.byteLength);
      if (size > (header.declaredBytes ?? 0n)) {
        throw new RpcFailure(status.INVALID_ARGUMENT, null);
      }
      for (let offset = 0; offset < value.byteLength; offset += 32 * 1024) {
        await write({
          content: Buffer.from(value.subarray(offset, offset + 32 * 1024)),
        });
      }
    }
    if (size !== header.declaredBytes) {
      throw new RpcFailure(status.INVALID_ARGUMENT, null);
    }
    sink.end({ complete: {} });
  };
  signal.addEventListener("abort", cancel, { once: true });
  if (signal.aborted) {
    cancel();
  }
  try {
    if (!stream) {
      return await receipt;
    }
    const [accepted] = await Promise.all([receipt, pump(stream)]);
    return accepted;
  } catch (error) {
    stream?.cancel();
    throw error;
  } finally {
    signal.removeEventListener("abort", cancel);
    await reader.cancel().catch(() => void 0);
    reader.releaseLock();
  }
}
