import * as auth from "@chapchoo/rpc-client/wire/authentication";
import * as computers from "@chapchoo/rpc-client/wire/computers";
import { agentPaletteKeys } from "@chapchoo/web-core/agent-profile";
import { callClient, invokeClient, wireTime } from "./clientProtocol";
import { connectionErrorKind } from "./clientConnections";
import { desktop } from "./desktop";
import type { ClientScope } from "./clientProtocol";
import type {
  Agent,
  AgentDraft,
  AgentOperations,
  Connection,
  DeviceProgress,
  Environment,
  Profile,
} from "./desktop";

const pageSize = 20;
const macEnvironment = "this-mac";

async function all<T>(
  read: (after: string | undefined) => Promise<{
    items: T[];
    nextAfter?: string;
  }>,
): Promise<T[]> {
  const result: T[] = [];
  const observed = new Set<string>();
  let cursor: string | undefined;
  do {
    const response = await read(cursor);
    result.push(...response.items);
    cursor = response.nextAfter;
    if (cursor && observed.has(cursor))
      throw new Error("The catalogue could not be read.");
    if (cursor) observed.add(cursor);
  } while (cursor);
  return result;
}

function agent(value: computers.Agent, scope: ClientScope): Agent {
  const paletteKey = agentPaletteKeys.find((key) => key === value.paletteKey);
  if (
    value.teamId !== scope.workspaceId ||
    !paletteKey ||
    !value.profileImageAssetKey
  ) {
    throw new Error("The Agent record did not match this workspace.");
  }
  return {
    id: value.id,
    name: value.name,
    handle: value.handle,
    imageId: value.profileImageId,
    imageAssetKey: value.profileImageAssetKey,
    paletteKey,
    authenticationName: value.authentication?.name,
  };
}

function connection(record: auth.Authentication): Connection {
  if (
    record.kind !== auth.Kind.KIND_CHATGPT &&
    record.kind !== auth.Kind.KIND_OPENAI_API_KEY
  ) {
    throw new Error("This model connection type is unavailable.");
  }
  return {
    id: record.id,
    name: record.name,
    createdAt: record.createdAt ? wireTime(record.createdAt) : undefined,
    email: record.email,
    kind:
      record.kind === auth.Kind.KIND_CHATGPT ? "chat_gpt" : "openai_api_key",
  };
}

function device(progress: auth.DeviceProgress): DeviceProgress {
  const identity = {
    attemptId: progress.attemptId,
    expiresAt: wireTime(progress.expiresAt),
  };
  if (progress.pending) {
    return {
      ...identity,
      state: {
        status: "pending",
        userCode: progress.pending.userCode,
        nextCheckAt: wireTime(progress.pending.nextCheckAt),
      },
    };
  }
  if (progress.registered) {
    return {
      ...identity,
      state: {
        status: "registered",
        authenticationId: progress.registered.authenticationId,
      },
    };
  }
  const states = [
    "starting",
    "checking",
    "exchanging",
    "cancelled",
    "expired",
    "failed",
    "superseded",
    "uncertain",
  ] as const;
  const status = states.find((candidate) => progress[candidate] !== undefined);
  if (!status) throw new Error("The sign-in status could not be read.");
  return { ...identity, state: { status } };
}

function uncertain(error: unknown): boolean {
  return ["transport", "unexpected_response"].includes(
    connectionErrorKind(error),
  );
}

export interface ModelAttempt {
  requestId: string;
  fingerprint: string;
}

async function modelFingerprint(value: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(value),
  );
  return Array.from(new Uint8Array(digest)).join(",");
}

export function remoteAgents(
  scope: ClientScope,
  contextKey: string,
  attempts: Map<string, ModelAttempt>,
): AgentOperations {
  const personal: auth.Scope = { personal: {} };
  const workspace: auth.Scope = { teamId: scope.workspaceId };

  async function authenticationList(
    owner: auth.Scope,
  ): Promise<auth.Authentication[]> {
    return all((after) =>
      callClient(
        scope,
        "list_authentications",
        auth.ListRequest,
        auth.AuthenticationList,
        {
          scope: owner,
          after,
          limit: pageSize,
        },
      ),
    );
  }

  async function authenticationResult(
    requestId: string,
  ): Promise<auth.HistoricalResult> {
    return callClient(
      scope,
      "authentication_result",
      auth.RequestResultRequest,
      auth.HistoricalResult,
      { requestId },
    );
  }

  async function modelAttempt<Result>(
    requestId: string,
    fingerprint: string,
    submit: (id: string) => Promise<Result>,
  ): Promise<Result> {
    const pending = attempts.get(contextKey);
    if (pending && pending.fingerprint !== fingerprint) {
      const result = await authenticationResult(pending.requestId);
      if (!result.accepted) {
        throw new Error("Pending model connection result", {
          cause: "model_attempt_pending",
        });
      }
    }
    const id =
      pending?.fingerprint === fingerprint ? pending.requestId : requestId;
    const attempt = { requestId: id, fingerprint };
    attempts.set(contextKey, attempt);
    try {
      const result = await submit(id);
      if (attempts.get(contextKey) === attempt) attempts.delete(contextKey);
      return result;
    } catch (failure) {
      // Malformed or temporarily unavailable receipt reads cannot settle a write.
      if (
        ["invalid_input", "access_denied"].includes(
          connectionErrorKind(failure),
        ) &&
        attempts.get(contextKey) === attempt
      )
        attempts.delete(contextKey);
      throw failure;
    }
  }

  return {
    async agents(): Promise<Agent[]> {
      const records = await all((after) =>
        callClient(
          scope,
          "list_agents",
          computers.AgentListRequest,
          computers.AgentList,
          {
            teamId: scope.workspaceId,
            page: { after, limit: pageSize },
          },
        ),
      );
      return records.map((record) => agent(record, scope));
    },
    async profiles(): Promise<Profile[]> {
      const records = await all((after) =>
        callClient(
          scope,
          "list_profiles",
          computers.Page,
          computers.AgentProfileImages,
          {
            after,
            limit: pageSize,
          },
        ),
      );
      return records.map(({ id, internalName, assetKey }) => ({
        id,
        name: internalName,
        assetKey,
      }));
    },
    async environments(): Promise<Environment[]> {
      const [choices, mac] = await Promise.all([
        all((after) =>
          callClient(
            scope,
            "list_environments",
            computers.Page,
            computers.ProviderChoices,
            {
              after,
              limit: pageSize,
            },
          ),
        ),
        invokeClient<boolean>(scope, "desktop_mac_host_available", {}),
      ]);
      const environments = choices.flatMap(
        ({ id, name, kind }): Environment[] => {
          switch (kind) {
            case computers.ProviderKind.PROVIDER_KIND_KUBERNETES:
              return [{ id, name, kind: "kubernetes" }];
            case computers.ProviderKind.PROVIDER_KIND_DOCKER:
              return [{ id, name, kind: "docker" }];
            default:
              return [];
          }
        },
      );
      if (mac)
        environments.push({
          id: macEnvironment,
          name: "Use this Mac",
          title: "This Mac",
          kind: "mac",
        });
      return environments;
    },
    async connections(): Promise<Connection[]> {
      const shared = authenticationList(workspace).catch((failure: unknown) => {
        if (connectionErrorKind(failure) === "access_denied") return [];
        throw failure;
      });
      const [personalRecords, teamRecords] = await Promise.all([
        authenticationList(personal),
        shared,
      ]);
      return [...personalRecords, ...teamRecords].map(connection);
    },
    async registerKey(requestId, name, key): Promise<Connection> {
      return modelAttempt(
        requestId,
        await modelFingerprint(JSON.stringify(["key", name, key])),
        async (id) => {
          let accepted: auth.AcceptedResult | undefined;
          try {
            accepted = await callClient(
              scope,
              "register_key",
              auth.RegisterKeyRequest,
              auth.AcceptedResult,
              {
                scope: personal,
                requestId: id,
                name,
                key: new TextEncoder().encode(key),
              },
            );
          } catch (failure) {
            if (!uncertain(failure)) throw failure;
            accepted = (await authenticationResult(id)).accepted;
            if (!accepted) throw failure;
          }
          if (!accepted.record)
            throw new Error("The model connection could not be saved.");
          return {
            id: accepted.record.authenticationId,
            name,
            kind: "openai_api_key",
          };
        },
      );
    },
    async startDevice(requestId, name): Promise<DeviceProgress> {
      return modelAttempt(
        requestId,
        await modelFingerprint(JSON.stringify(["device", name])),
        async (id) => {
          try {
            return device(
              await callClient(
                scope,
                "start_device",
                auth.StartDeviceRequest,
                auth.DeviceProgress,
                { scope: personal, requestId: id, name, target: undefined },
              ),
            );
          } catch (failure) {
            if (!uncertain(failure)) throw failure;
            const attempt = (await authenticationResult(id)).accepted?.device
              ?.attemptId;
            if (!attempt) throw failure;
            return this.pollDevice(attempt);
          }
        },
      );
    },
    async pollDevice(attemptId: string): Promise<DeviceProgress> {
      return device(
        await callClient(
          scope,
          "poll_device",
          auth.DeviceRequest,
          auth.DeviceProgress,
          { attemptId },
        ),
      );
    },
    async cancelDevice(
      attemptId: string,
      requestId: string,
    ): Promise<DeviceProgress> {
      return device(
        await callClient(
          scope,
          "cancel_device",
          auth.CancelDeviceRequest,
          auth.DeviceProgress,
          { attemptId, requestId },
        ),
      );
    },
    openDevice: desktop.openDevice,
    async updateProfile(current, draft): Promise<Agent> {
      const saved = await callClient(
        { ...scope, agentId: current.id, agentHandle: current.handle },
        "update_agent_profile",
        computers.UpdateAgentProfileRequest,
        computers.Agent,
        {
          agentId: current.id,
          name: draft.name,
          profileImageId: draft.imageId,
          paletteKey: draft.paletteKey,
          expected: {
            name: current.name,
            profileImageId: current.imageId,
            paletteKey: current.paletteKey,
          },
        },
      );
      if (saved.id !== current.id)
        throw new Error("The saved Agent did not match this profile.");
      return agent(saved, scope);
    },
    async getSystemPrompt(current): Promise<string> {
      const saved = await callClient(
        { ...scope, agentId: current.id, agentHandle: current.handle },
        "get_system_prompt",
        computers.AgentRequest,
        computers.SystemPrompt,
        { agentId: current.id },
      );
      return saved.content;
    },
    async saveSystemPrompt(current, content): Promise<string> {
      const saved = await callClient(
        { ...scope, agentId: current.id, agentHandle: current.handle },
        "save_system_prompt",
        computers.SaveSystemPromptRequest,
        computers.SystemPrompt,
        { agentId: current.id, content },
      );
      return saved.content;
    },
    async checkHandle(candidate): Promise<boolean> {
      const { available } = await callClient(
        scope,
        "check_agent_handle",
        computers.AgentHandleRequest,
        computers.HandleAvailability,
        { teamId: scope.workspaceId, candidate },
      );
      return available;
    },
    async createAgent(draft: AgentDraft): Promise<Agent> {
      const { environmentId, ...profile } = draft;
      if (!environmentId) throw new Error("Choose an execution environment.");
      if (environmentId === macEnvironment) {
        const reply = await invokeClient<number[]>(
          scope,
          "desktop_create_mac_agent",
          {
            draft: profile,
          },
        );
        return agent(computers.Agent.decode(Uint8Array.from(reply)), scope);
      }
      try {
        const result = await callClient(
          scope,
          "create_agent",
          computers.CreateAgentRequest,
          computers.CreateAgentResult,
          {
            requestId: draft.requestId,
            providerId: environmentId,
            name: draft.name,
            teamId: scope.workspaceId,
            handle: draft.handle,
            profileImageId: draft.imageId,
            paletteKey: draft.paletteKey,
            authenticationId: draft.authenticationId,
          },
        );
        if (!result.agent) throw new Error("The created Agent was not found.");
        return agent(result.agent, scope);
      } catch (failure) {
        if (!uncertain(failure)) throw failure;
        const result = await callClient(
          scope,
          "creation_result",
          computers.CreationResultRequest,
          computers.HistoricalCreationResult,
          {
            requestId: draft.requestId,
          },
        );
        if (!result.present || result.present.teamId !== scope.workspaceId)
          throw failure;
        const saved = await callClient(
          scope,
          "get_agent_in_team",
          computers.TeamAgentRequest,
          computers.Agent,
          {
            teamId: scope.workspaceId,
            handle: draft.handle,
          },
        );
        if (saved.id !== result.present.assignedAgentId)
          throw new Error("The created Agent was not found.");
        return agent(saved, scope);
      }
    },
  };
}
