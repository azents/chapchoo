import { invoke } from "@tauri-apps/api/core";
import type { AgentPaletteKey } from "@chapchoo/web-core/agent-profile";

export type CodexSource = "managed" | "local";

export interface Agent {
  id: string;
  name: string;
  handle: string;
  imageId: string;
  imageAssetKey: string;
  paletteKey: AgentPaletteKey;
  authenticationName?: string | null;
}

export interface Profile {
  id: string;
  name: string;
  assetKey: string;
}

export interface Environment {
  id: string;
  name: string;
  kind: "docker" | "kubernetes" | "mac";
  title?: string;
}

export interface Connection {
  id: string;
  name: string;
  kind: "chat_gpt" | "openai_api_key";
  createdAt?: number;
  email?: string | null;
}

export interface AgentDraft {
  requestId: string;
  name: string;
  handle: string;
  imageId: string;
  paletteKey: AgentPaletteKey;
  authenticationId: string;
  environmentId?: string;
}

export type ProfileDraft = Pick<Agent, "name" | "imageId" | "paletteKey">;

export interface DeviceProgress {
  attemptId: string;
  expiresAt: number;
  state:
    | { status: "pending"; userCode: string; nextCheckAt: number }
    | { status: "registered"; authenticationId: string }
    | {
        status:
          | "starting"
          | "checking"
          | "exchanging"
          | "cancelled"
          | "expired"
          | "failed"
          | "superseded"
          | "uncertain";
      };
}

async function catalogue<T extends { id: string }>(
  command: string,
): Promise<T[]> {
  const all: T[] = [];
  let after: string | null = null;
  for (;;) {
    const page: T[] = await invoke(command, { after });
    all.push(...page);
    const last = page.at(-1);
    if (page.length < 50 || !last) return all;
    if (last.id === after) throw new Error("Invalid catalogue cursor");
    after = last.id;
  }
}

export const desktop = {
  start: (): Promise<{ codexSource: CodexSource }> => invoke("desktop_start"),
  agents: (): Promise<Agent[]> => catalogue("desktop_agents"),
  connections: (): Promise<Connection[]> => catalogue("desktop_connections"),
  profiles: (): Promise<Profile[]> => catalogue("desktop_profiles"),
  updateProfile: (agent: Agent, draft: ProfileDraft): Promise<Agent> =>
    invoke("desktop_update_agent_profile", {
      agentId: agent.id,
      draft,
      expected: {
        name: agent.name,
        imageId: agent.imageId,
        paletteKey: agent.paletteKey,
      },
    }),
  checkHandle: (candidate: string): Promise<boolean> =>
    invoke("desktop_check_agent_handle", { candidate }),
  getSystemPrompt: (agent: Agent): Promise<string> =>
    invoke("desktop_get_system_prompt", { agentId: agent.id }),
  saveSystemPrompt: (agent: Agent, content: string): Promise<string> =>
    invoke("desktop_save_system_prompt", { agentId: agent.id, content }),
  registerKey: (
    requestId: string,
    name: string,
    key: string,
  ): Promise<Connection> =>
    invoke<Connection>("desktop_register_key", { requestId, name, key }),
  startDevice: (requestId: string, name: string): Promise<DeviceProgress> =>
    invoke<DeviceProgress>("desktop_start_device", { requestId, name }),
  pollDevice: (attemptId: string): Promise<DeviceProgress> =>
    invoke<DeviceProgress>("desktop_poll_device", { attemptId }),
  cancelDevice: (
    attemptId: string,
    requestId: string,
  ): Promise<DeviceProgress> =>
    invoke<DeviceProgress>("desktop_cancel_device", { attemptId, requestId }),
  openDevice: (): Promise<void> => invoke("desktop_open_device"),
  createAgent: ({
    requestId,
    name,
    handle,
    imageId,
    paletteKey,
    authenticationId,
  }: AgentDraft): Promise<Agent> =>
    invoke<Agent>("desktop_create_agent", {
      draft: { requestId, name, handle, imageId, paletteKey, authenticationId },
    }),
  codexSource: (source: CodexSource): Promise<void> =>
    invoke<void>("desktop_codex_source", { source }),
};

export type AgentOperations = Pick<
  typeof desktop,
  | "agents"
  | "connections"
  | "profiles"
  | "updateProfile"
  | "getSystemPrompt"
  | "saveSystemPrompt"
  | "checkHandle"
  | "registerKey"
  | "startDevice"
  | "pollDevice"
  | "cancelDevice"
  | "openDevice"
  | "createAgent"
> & { environments?: () => Promise<Environment[]> };

const errors: Record<string, string> = {
  keychain: "Allow Chapchoo to use its key in Keychain, then try again.",
  already_open: "Chapchoo is already open.",
  storage: "Chapchoo could not open its local storage.",
  workspace: "The workspace could not be prepared. Try saving the Agent again.",
  runtime: "Codex could not start. Check the runtime in Settings.",
  local_codex_missing:
    "Install Codex 0.171.0 with npm install -g @openai/codex@0.171.0, or select Chapchoo-managed Codex in Settings.",
  local_codex_incompatible:
    "Update Local Codex to the supported 0.171.0 release, or select Chapchoo-managed Codex.",
  input_not_admitted:
    "The message could not be accepted. Try sending it again.",
  invalid_input: "Check the fields and try again.",
  not_found: "This item is no longer available.",
  conflict: "The saved information changed. Try again.",
};
export function desktopError(error: unknown): string {
  return (
    (typeof error === "string" && errors[error]) ||
    "The operation is temporarily unavailable."
  );
}
