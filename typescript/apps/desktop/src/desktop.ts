import { invoke } from "@tauri-apps/api/core";
import type { AgentPaletteKey } from "@chapchoo/web-core/agent-profile";

export type CodexSource = "managed" | "local";

export interface Agent {
  id: string;
  name: string;
  handle: string;
  imageAssetKey: string;
  paletteKey: AgentPaletteKey;
}

export interface Profile {
  id: string;
  name: string;
  assetKey: string;
}

export interface Connection {
  id: string;
  name: string;
  kind: "chat_gpt" | "openai_api_key";
}

export interface AgentDraft {
  requestId: string;
  name: string;
  handle: string;
  imageId: string;
  paletteKey: AgentPaletteKey;
  authenticationId: string;
}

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

export interface Approval {
  responderToken: string;
  title: string;
  description: string | null;
  choices: Array<{ id: string; label: string }>;
}

export interface MessageReceipt {
  id: string;
  role: "user" | "agent";
  order: number;
}

export interface Conversation {
  id: string;
  source: "not_started" | "loading" | "ready";
  snapshot: string | null;
  messages: MessageReceipt[];
  pendingInput:
    (SubmittedInput & { requestId: string; status: InputStatus }) | null;
  completedInput: boolean;
  activity: "idle" | "running" | "requires_action" | null;
  activeWorkId: string | null;
  approvals: Approval[];
}

export interface SubmittedInput {
  id: string;
  conversationId: string;
}
export interface InputStatus {
  delivery: "queued" | "delivered" | "failed" | "possible_forwarding";
  preparationFailure: string | null;
  needsExecution: boolean;
}

interface SendDraft {
  agentId: string;
  conversationId: string | null;
  requestId: string;
  snapshot: string | null;
  text: string;
}

interface RetryDraft {
  agentId: string;
  conversationId: string;
  snapshot: string | null;
  originalInputId: string;
  originalRequestId: string;
  requestId: string;
}

export type InputAttempt =
  { kind: "send"; draft: SendDraft } | { kind: "retry"; draft: RetryDraft };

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
  createAgent: (draft: AgentDraft): Promise<Agent> =>
    invoke<Agent>("desktop_create_agent", { draft }),
  codexSource: (source: CodexSource): Promise<void> =>
    invoke<void>("desktop_codex_source", { source }),
  conversation: (
    agentId: string,
    before: number | null = null,
    requestId: string | null = null,
  ): Promise<Conversation | null> =>
    invoke<Conversation | null>("desktop_conversation", {
      agentId,
      before,
      requestId,
    }),
  readMessage: async (
    agentId: string,
    conversationId: string,
    messageId: string,
  ): Promise<string> => {
    const decoder = new TextDecoder();
    let body = "";
    let offset = 0;
    for (;;) {
      const chunk: { bytes: number[]; totalBytes: number } = await invoke(
        "desktop_read_message",
        {
          agentId,
          conversationId,
          messageId,
          offset,
        },
      );
      offset += chunk.bytes.length;
      const more = offset < chunk.totalBytes;
      body += decoder.decode(Uint8Array.from(chunk.bytes), { stream: more });
      if (!more) return body;
      if (chunk.bytes.length === 0) throw new Error("Incomplete message");
    }
  },
  submitInput: (attempt: InputAttempt): Promise<SubmittedInput> =>
    invoke(attempt.kind === "send" ? "desktop_send" : "desktop_retry", {
      draft: attempt.draft,
    }),
  resumeInput: (
    agentId: string,
    input: SubmittedInput & { requestId: string },
  ): Promise<void> =>
    invoke("desktop_resume", {
      agentId,
      conversationId: input.conversationId,
      inputId: input.id,
      requestId: input.requestId,
    }),
  stop: (draft: {
    agentId: string;
    conversationId: string;
    snapshot: string;
    workId: string;
    requestId: string;
  }): Promise<void> => invoke("desktop_stop", { draft }),
  answer: (draft: {
    agentId: string;
    conversationId: string;
    snapshot: string;
    requestId: string;
    responderToken: string;
    optionId: string;
  }): Promise<string> => invoke("desktop_answer", { draft }),
};

const errors: Record<string, string> = {
  background_approval:
    "Enable Chapchoo in System Settings under Login Items & Extensions, then try again.",
  background_unavailable:
    "Chapchoo could not connect to its background runtime. Try again.",
  stop_rejected: "Codex did not accept Stop for this work.",
  stop_uncertain: "Chapchoo could not confirm that Codex received Stop.",
  keychain: "Allow Chapchoo to use its key in Keychain, then try again.",
  already_open: "Chapchoo is already open.",
  storage: "Chapchoo could not open its local storage.",
  workspace: "The workspace could not be prepared. Try saving the Agent again.",
  retirement:
    "Chapchoo could not confirm the previous Codex execution stopped. Restart this Mac before running this Agent again.",
  runtime: "Codex could not start. Check the runtime in Settings.",
  local_codex_missing:
    "Install Codex 0.171.0 with npm install -g @openai/codex@0.171.0, or select Chapchoo-managed Codex in Settings.",
  local_codex_incompatible:
    "Update Local Codex to the supported 0.171.0 release, or select Chapchoo-managed Codex.",
  invalid_input: "Check the fields and try again.",
  not_found: "This item is no longer available.",
  conflict: "The saved information changed. Try again.",
  connection_unavailable: "Codex could not use this model connection.",
  runtime_preparation:
    "Codex preparation failed. Check the network and runtime setting before retrying.",
  native_rejected: "Codex did not accept the setup.",
  source_unavailable: "The previous Codex conversation is unavailable.",
  local_codex: "The selected Codex executable is unavailable.",
};
export function desktopError(error: unknown): string {
  return (
    (typeof error === "string" && errors[error]) ||
    "The operation is temporarily unavailable."
  );
}
