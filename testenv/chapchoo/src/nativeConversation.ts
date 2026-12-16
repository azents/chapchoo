import { setTimeout } from "node:timers/promises";
import { credentials, Metadata } from "@grpc/grpc-js";
import {
  AuthenticationClient,
  TeamManagementClient,
} from "@chapchoo/rpc-client/accounts";
import { AuthenticationsClient } from "@chapchoo/rpc-client/authentication";
import {
  ConversationsClient,
  MessageRole,
} from "@chapchoo/rpc-client/conversations";
import type {
  HarnessSupply,
  MessagePageFrame,
  OwnerConversation,
  CurrentSystemPrompt,
} from "@chapchoo/rpc-client/conversations";
import {
  AgentsClient,
  ComputersClient,
  ProviderCatalogClient,
  Action,
  Power,
  Connectivity,
  Phase,
} from "@chapchoo/rpc-client/computers";
import type {
  CallOptions,
  ClientUnaryCall,
  requestCallback,
} from "@grpc/grpc-js";
import type { Assembly } from "./assembly.js";

type Unary<I, O> = (
  input: I,
  metadata: Metadata,
  options: CallOptions,
  callback: requestCallback<O>,
) => ClientUnaryCall;
async function poll<T>(
  read: () => Promise<T>,
  ready: (value: T) => boolean,
): Promise<T> {
  const signal = AbortSignal.timeout(180_000);
  while (true) {
    signal.throwIfAborted();
    const value = await read();
    if (ready(value)) return value;
    await setTimeout(100, undefined, { signal });
  }
}
/** Disposable prerequisite state uses the same public RPC admission as the UI. */
export async function nativeConversation(
  assembly: Assembly,
  supply: HarnessSupply = {
    existingCodexPath: "/opt/chapchoo/codex-fixture",
  },
  cohort: "initial" | "fresh-after-cutover" = "initial",
): Promise<{
  agentId: string;
  chatPath: string;
  current: () => Promise<OwnerConversation>;
  systemPrompt: () => Promise<CurrentSystemPrompt>;
  holdWork: () => Promise<() => Promise<void>>;
  requestFixtureHangup: () => Promise<void>;
  diagnostics: () => Promise<string>;
  pendingInputs: () => Promise<number>;
  replaceFixtureKey: () => Promise<void>;
  close: (expectedRequestId?: string) => Promise<void>;
}> {
  const docker = assembly.docker;
  const fresh = cohort === "fresh-after-cutover";
  if (!docker)
    throw new Error("Conversation acceptance requires an owned Docker fixture");
  const endpoint = assembly.generalRpcEndpoint;
  const options = { "grpc.enable_retries": 0 };
  const auth = new AuthenticationClient(
    endpoint,
    credentials.createInsecure(),
    options,
  );
  const teams = new TeamManagementClient(
    endpoint,
    credentials.createInsecure(),
    options,
  );
  const agents = new AgentsClient(
    endpoint,
    credentials.createInsecure(),
    options,
  );
  const computers = new ComputersClient(
    endpoint,
    credentials.createInsecure(),
    options,
  );
  const catalog = new ProviderCatalogClient(
    endpoint,
    credentials.createInsecure(),
    options,
  );
  const keys = new AuthenticationsClient(
    endpoint,
    credentials.createInsecure(),
    options,
  );
  const conversations = new ConversationsClient(
    endpoint,
    credentials.createInsecure(),
    options,
  );
  const clients = [
    auth,
    teams,
    agents,
    computers,
    catalog,
    keys,
    conversations,
  ];
  let token: string | null = null;
  let agentId: string | null = null;
  let provider: Awaited<ReturnType<Assembly["startDockerProvider"]>> | null =
    null;
  let stage = "initialize";
  const authentication = () => {
    const metadata = new Metadata();
    if (token) metadata.set("authorization", `Bearer ${token}`);
    return metadata;
  };
  const call = <I, O>(
    method: Unary<I, O>,
    input: I,
    budgetMs = 15_000,
  ): Promise<O> =>
    new Promise((resolve, reject) => {
      method(
        input,
        authentication(),
        { deadline: Date.now() + budgetMs },
        (error, result) => {
          if (error || result === undefined)
            reject(
              new Error(
                `Conversation fixture ${stage} RPC failed (${error?.code ?? "missing"}); response withheld`,
              ),
            );
          else resolve(result);
        },
      );
    });
  const close = async (expectedRequestId?: string): Promise<void> => {
    try {
      if (agentId) {
        // Browser Stop and queue-owned Start replace the creation predecessor.
        // Observe the current owned intent once; never retry a deletion mutation.
        const predecessor =
          expectedRequestId ??
          (await call(agents.get.bind(agents), { agentId })).computer
            ?.requestId;
        if (!predecessor)
          throw new Error(
            "Conversation cleanup requires its current lifecycle intent",
          );
        await call(computers.requestLifecycle.bind(computers), {
          agentId,
          requestId: fresh
            ? "fresh-conversation-delete"
            : "conversation-delete",
          expectedRequestId: predecessor,
          action: Action.ACTION_DELETE,
        });
        try {
          await poll(() => docker.productAbsent(), Boolean);
        } catch (error) {
          const resources = await docker.cleanupSummary();
          throw new Error(
            `Conversation cleanup unconfirmed (${resources}); Provider: ${provider?.diagnostic() ?? "not observed"}`,
            { cause: error },
          );
        }
      }
    } finally {
      for (const client of clients) client.close();
    }
  };
  try {
    if (!fresh) await assembly.initializeAdministrator();
    stage = "login";
    token = (await call(auth.passwordLogin.bind(auth), assembly.administrator))
      .token;
    stage = "team";
    const team = (await call(teams.listTeams.bind(teams), {})).items[0];
    if (!team) throw new Error("Conversation fixture requires a personal Team");
    provider = fresh
      ? await assembly.reuseCutoverProvider()
      : await assembly.startDockerProvider();
    stage = "provider";
    const available = await poll(
      () => call(catalog.list.bind(catalog), { limit: 20 }),
      (value) => value.items.length === 1,
    );
    const providerId = available.items[0]?.id;
    if (!providerId)
      throw new Error("Conversation fixture requires its registered Provider");
    if (fresh) docker.verifyBoundProvider(providerId);
    else docker.bindProvider(providerId);
    stage = "image";
    const image = (
      await call(agents.listProfileImages.bind(agents), { limit: 20 })
    ).items[0];
    if (!image)
      throw new Error("Conversation fixture requires a catalogue image");
    const key = Buffer.from(
      fresh
        ? "disposable-fresh-conversation-key"
        : "disposable-native-conversation-key",
    );
    let authenticationId: string | undefined;
    stage = "key";
    try {
      authenticationId = (
        await call(keys.registerKey.bind(keys), {
          scope: { personal: {} },
          requestId: fresh ? "fresh-conversation-key" : "conversation-key",
          name: fresh
            ? "Fresh deterministic fixture only"
            : "Deterministic fixture only",
          key,
        })
      ).record?.authenticationId;
    } finally {
      key.fill(0);
    }
    if (!authenticationId)
      throw new Error("Conversation fixture key registration was not observed");
    const appliedAuthenticationId = authenticationId;
    stage = "create";
    // Freeze only this owned Provider before creating work. Select the explicit
    // supply before any Connector can start.
    const creationRequest = fresh
      ? "fresh-conversation-create"
      : "conversation-create";
    const agent = await provider.whileSuspended(async () => {
      const agent = (
        await call(agents.create.bind(agents), {
          requestId: creationRequest,
          providerId,
          authenticationId,
          teamId: team.id,
          handle: fresh ? "fresh-chat-agent" : "chat-agent",
          name: fresh ? "Fresh conversation fixture" : "Conversation fixture",
          profileImageId: image.id,
          paletteKey: "sage",
        })
      ).agent;
      if (!agent)
        throw new Error("Conversation fixture Agent was not returned");
      agentId = agent.id;
      stage = "select-native-supply";
      await call(conversations.saveSupply.bind(conversations), {
        agentId,
        requestId: "conversation-fixture-supply",
        supply,
      });
      return agent;
    });
    stage = "connect";
    await poll(
      () => call(agents.get.bind(agents), { agentId: agent.id }),
      (value) => {
        if (value.computer?.phase === Phase.PHASE_BLOCKED) {
          throw new Error(
            "Conversation fixture native allocation is blocked; no mutation retry",
          );
        }
        return (
          value.computer?.power === Power.POWER_RUNNING &&
          value.computer.connector === Connectivity.CONNECTIVITY_CONNECTED &&
          value.computer.phase === Phase.PHASE_COMPLETED &&
          value.computer.requestId === creationRequest
        );
      },
    );
    return {
      agentId: agent.id,
      chatPath: `/teams/my/agents/${agent.handle}/chat`,
      current: () =>
        call(conversations.current.bind(conversations), { agentId: agent.id }),
      systemPrompt: () =>
        call(conversations.systemPrompt.bind(conversations), {
          agentId: agent.id,
        }),
      holdWork: async (): Promise<() => Promise<void>> => {
        const target = await docker.current();
        await docker.holdConversationWork(target);
        return async (): Promise<void> => {
          const current = await docker.current();
          if (current.volume !== target.volume) {
            throw new Error(
              "Conversation work barrier lost its original saved volume",
            );
          }
          await docker.releaseConversationWork(current);
        };
      },
      requestFixtureHangup: async () =>
        docker.requestFixtureHangup(await docker.current()),
      diagnostics: async () => {
        const current = await call(
          conversations.current.bind(conversations),
          {
            agentId: agent.id,
          },
          2_000,
        );
        const capture = current.conversation;
        const startup = current.startup;
        const result = [
          `capture=${capture?.status ?? -1}`,
          `foreground=${current.observedNative?.foreground ?? -1}`,
          `startup=${startup?.failed ?? (startup?.sessionReady ? 20 : startup?.possibleForwarding ? 10 : 0)}`,
        ];
        const native = await docker.current();
        result.push(await docker.conversationPublicationStages(native));
        if (capture?.conversationId) {
          const frames: AsyncIterable<MessagePageFrame> =
            conversations.readMessagePage(
              {
                scope: {
                  agentId: agent.id,
                  conversationId: capture.conversationId,
                },
                limit: 25,
                teamId: agent.teamId,
                cachedHead: undefined,
              },
              authentication(),
              { deadline: Date.now() + 2_000 },
            );
          let receipts: MessagePageFrame["region"];
          for await (const frame of frames) {
            if (frame.region) receipts = frame.region;
          }
          if (!receipts) throw new Error("Missing message receipt region");
          result.push(
            `userReceipts=${receipts.messages.filter((message) => message.role === MessageRole.MESSAGE_ROLE_USER).length}`,
            `agentReceipts=${receipts.messages.filter((message) => message.role === MessageRole.MESSAGE_ROLE_AGENT).length}`,
            `inputProvenance=${receipts.messages.filter((message) => message.sourceInputRequestId !== undefined).length}`,
          );
        }
        if (capture?.snapshotId) {
          const scope = {
            agentId: agent.id,
            conversationId: capture.conversationId,
            target: { snapshotId: capture.snapshotId },
          };
          const pending = await call(
            conversations.inputs.bind(conversations),
            {
              scope,
              before: undefined,
              limit: 25,
              knownIds: [],
            },
            2_000,
          );
          result.push(`inputs=${pending.inputs.length}`);
          if (pending.latest) {
            const input = await call(
              conversations.inputResult.bind(conversations),
              {
                agentId: agent.id,
                conversationId: capture.conversationId,
                requestId: pending.latest.requestId,
              },
              2_000,
            );
            result.push(
              `admitted=${input.acceptance ? 1 : 0}`,
              `owner=${input.ownership}`,
              `setup=${input.preparation?.failed ?? (input.preparation?.sessionReady ? 20 : input.preparation?.possibleForwarding ? 10 : 0)}`,
              `delivery=${input.delivery?.failed ? 1 : input.delivery?.insertedNativeMessageId ? 20 : input.delivery?.steered ? 30 : input.delivery?.possibleForwarding ? 10 : 0}`,
            );
          }
        }
        return result.join(";");
      },
      pendingInputs: async () => {
        const current = await call(conversations.current.bind(conversations), {
          agentId: agent.id,
        });
        const selected = current.conversation;
        if (!selected?.snapshotId) {
          throw new Error(
            "Conversation source is not ready for pending-input inspection",
          );
        }
        const pending = await call(conversations.inputs.bind(conversations), {
          scope: {
            agentId: agent.id,
            conversationId: selected.conversationId,
            target: { snapshotId: selected.snapshotId },
          },
          before: undefined,
          limit: 25,
          knownIds: [],
        });
        return pending.inputs.length;
      },
      replaceFixtureKey: async () => {
        if (fresh)
          throw new Error("Replacement applies only to the retained cohort");
        stage = "replace-fixture-key";
        const replacement = Buffer.from("disposable-replaced-conversation-key");
        try {
          const changed = await call(keys.replaceKey.bind(keys), {
            scope: { personal: {} },
            requestId: "conversation-key-replacement",
            authenticationId: appliedAuthenticationId,
            expectedRequestId: "conversation-key",
            key: replacement,
          });
          if (changed.record?.authenticationId !== appliedAuthenticationId) {
            throw new Error(
              "Key replacement did not retain its registered identity",
            );
          }
        } finally {
          replacement.fill(0);
        }
      },
      close,
    };
  } catch (error) {
    try {
      await close();
    } catch (cleanup) {
      throw new AggregateError(
        [error, cleanup],
        "Conversation fixture failed and cleanup was unconfirmed",
      );
    }
    throw error;
  }
}
