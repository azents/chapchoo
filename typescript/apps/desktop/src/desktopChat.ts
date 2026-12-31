import type { InputAttemptDisposition } from "@chapchoo/rpc-client/wire/conversations";
import type {
  HarnessSupplyChoice,
  SavedHarnessSupply,
} from "@chapchoo/web-core/conversation-types";
import type { NativeAttachmentAccess } from "@chapchoo/chat/components/ChatFiles";
import { Channel, invoke } from "@tauri-apps/api/core";
import { projectMessagePage } from "@chapchoo/web-core/conversation-message-projection";
import {
  readProjectionBytes,
  readProjectionRecord,
} from "@chapchoo/web-core/conversation-projection";
import { readProjectedRegion } from "@chapchoo/web-core/conversation-region-projection";
import {
  conversationAnswer,
  conversationReadInteger,
} from "@chapchoo/web-core/conversation-types";
import type { InstructionEvidenceView } from "@chapchoo/web-core/instruction-evidence";
import type {
  MessageProjection,
  MessageScope,
} from "@chapchoo/web-core/conversation-message-projection";
import type {
  ConversationMessageRegion,
  ConversationMessageWindow,
} from "@chapchoo/web-core/conversation-message-types";
import type {
  ConversationChunk,
  ProjectionFieldMetadata,
  ProjectionRecord,
  ProjectionRecordReader,
} from "@chapchoo/web-core/conversation-projection";
import type {
  ConversationProjectionReader,
  ConversationReadInput,
  ProjectedInputScope,
  ProjectedInputStatus,
} from "@chapchoo/web-core/conversation-region-projection";
import type {
  ChatProgress,
  ConversationAnchor,
  ConversationAnswer,
  ConversationHeader,
  ConversationRegion,
  InputAttemptKey,
  InputReceipt,
  InputHistoryAnchor,
} from "@chapchoo/web-core/conversation-types";

declare global {
  interface Window {
    __TAURI_INTERNALS__: { unregisterCallback(id: number): void };
  }
}

let outboxKey: Promise<CryptoKey> | undefined;

export function desktopOutboxKey(): Promise<CryptoKey> {
  outboxKey ??= invoke<number[]>("desktop_chat_outbox_key")
    .then(async (value) => {
      const bytes = new Uint8Array(value);
      value.fill(0);
      try {
        return await crypto.subtle.importKey("raw", bytes, "AES-GCM", false, [
          "encrypt",
          "decrypt",
        ]);
      } finally {
        bytes.fill(0);
      }
    })
    .catch((error: unknown) => {
      outboxKey = undefined;
      throw error;
    });
  return outboxKey;
}

type Native = NonNullable<ConversationHeader["native"]>;
type Observed = Pick<
  ConversationHeader,
  "workId" | "preparation" | "appliedSupply" | "appliedAuthenticationId"
> & {
  foreground: ConversationHeader["foreground"];
  progress?:
    | Exclude<ChatProgress, { kind: "external" }>
    | { kind: "external"; displayName: string | null };
};
type Capture = Pick<
  ConversationHeader,
  "state" | "work" | "waitingForInput" | "startup" | "codexLaunchFailure"
> & {
  conversationId: string;
  snapshotId: string | null;
  native: Native | null;
  observed: Observed | null;
};

interface NativeHeader {
  workspaceMaintenance?: boolean;
  capture: Capture | null;
  savedAuthenticationId: string | null;
  attachmentUploadAvailable?: boolean;
}

async function current(agentId: string): Promise<ConversationHeader> {
  const {
    capture,
    savedAuthenticationId,
    attachmentUploadAvailable,
    workspaceMaintenance,
  } = await invoke<NativeHeader>("chat_current", { agentId });
  const available = {
    workspaceMaintenance,
    agentId,
    savedAuthenticationId: savedAuthenticationId ?? undefined,
    attachmentUploadAvailable,
  };
  if (!capture) {
    return { ...available, state: "notStarted", foreground: "unavailable" };
  }
  const { conversationId, snapshotId, observed, native } = capture;
  const progress = observed?.progress;
  return {
    ...available,
    conversationId,
    state: capture.state,
    source: snapshotId ? { agentId, conversationId, snapshotId } : undefined,
    native: native ?? undefined,
    foreground: observed?.foreground ?? "unavailable",
    progress:
      progress?.kind === "external"
        ? { kind: "external", displayName: progress.displayName ?? undefined }
        : (progress ?? undefined),
    workId: observed?.workId ?? undefined,
    waitingForInput: capture.waitingForInput,
    work: capture.work ?? undefined,
    appliedSupply: observed?.appliedSupply ?? undefined,
    appliedAuthenticationId: observed?.appliedAuthenticationId ?? undefined,
    preparation: observed?.preparation ?? undefined,
    startup: capture.startup ?? undefined,
    codexLaunchFailure: capture.codexLaunchFailure ?? undefined,
  };
}

type NativeChunk = { offset: number; totalBytes: string; content: number[] };

async function chunk(
  command: string,
  args: Record<string, unknown>,
): Promise<ConversationChunk> {
  const value = await invoke<NativeChunk>(command, args);
  return {
    offset: value.offset,
    totalBytes: conversationReadInteger.parse(value.totalBytes),
    content: Uint8Array.from(value.content),
  };
}

function messageWindow(
  window: ConversationMessageWindow,
):
  | { type: "latest" }
  | { type: "before"; order: string }
  | { type: "after"; order: string; through?: string } {
  switch (window.type) {
    case "latest":
      return window;
    case "before":
      return { type: window.type, order: window.order.toString() };
    case "after":
      return {
        type: window.type,
        order: window.order.toString(),
        through: window.through?.toString(),
      };
  }
}

type NativeMessage = Omit<
  MessageProjection,
  "order" | "receivedAt" | "originalAcceptedAt" | "totalBytes"
> & {
  order: string;
  receivedAt: string;
  originalAcceptedAt: string | null;
  totalBytes: string;
};

type NativeMessagePageEvent =
  | { type: "message"; message: NativeMessage }
  | {
      type: "complete";
      through: string;
      conversationId: string | null;
      reset: boolean;
    };

async function readNativeMessages(
  agentId: string,
  expectedConversationId: string | null | undefined,
  range: ConversationMessageWindow,
): Promise<ConversationMessageRegion> {
  const messages: NativeMessage[] = [];
  const page = await new Promise<
    Extract<NativeMessagePageEvent, { type: "complete" }>
  >((resolve, reject) => {
    let completed = false;
    let timeout: number | undefined;
    const events = new Channel<NativeMessagePageEvent>((event) => {
      if (event.type === "message") {
        messages.push(event.message);
      } else {
        completed = true;
        window.clearTimeout(timeout);
        resolve(event);
      }
    });
    const failed = (error: unknown): void => {
      events.onmessage = (): void => {};
      window.__TAURI_INTERNALS__.unregisterCallback(events.id);
      reject(
        error instanceof Error
          ? error
          : new Error("Conversation message page failed", { cause: error }),
      );
    };
    void invoke("chat_messages", {
      scope: {
        agentId,
        conversationId: "",
        expectedConversationId: expectedConversationId ?? undefined,
      },
      window: messageWindow(range),
      events,
    }).then(() => {
      if (!completed)
        timeout = window.setTimeout(
          () => failed(new Error("Conversation message page is incomplete")),
          15_000,
        );
    }, failed);
  });
  return projectMessagePage(
    agentId,
    page.conversationId ?? undefined,
    page.reset ? { type: "latest" } : range,
    {
      through: conversationReadInteger.parse(page.through),
      messages: messages.map((message) => ({
        ...message,
        order: conversationReadInteger.parse(message.order),
        receivedAt: conversationReadInteger.parse(message.receivedAt),
        sourceInputId: message.sourceInputId ?? undefined,
        sourceInputRequestId: message.sourceInputRequestId ?? undefined,
        originalAcceptedAt:
          message.originalAcceptedAt === null
            ? undefined
            : conversationReadInteger.parse(message.originalAcceptedAt),
        totalBytes: conversationReadInteger.parse(message.totalBytes),
      })),
    },
  );
}

type NativeRecord = Omit<ProjectionRecord, "anchor" | "updatedOrdinal"> & {
  anchor: { ordinal: string; index: string };
  updatedOrdinal: string;
};

function record(value: NativeRecord): ProjectionRecord {
  return {
    ...value,
    anchor: {
      ordinal: conversationReadInteger.parse(value.anchor.ordinal),
      index: conversationReadInteger.parse(value.anchor.index),
    },
    updatedOrdinal: conversationReadInteger.parse(value.updatedOrdinal),
  };
}

function recordAnchor(
  value: ConversationAnchor | undefined,
): { ordinal: string; index: string } | undefined {
  return value
    ? { ordinal: value.ordinal.toString(), index: value.index.toString() }
    : undefined;
}

function inputAnchor(
  value: InputHistoryAnchor | undefined,
): { acceptedAt: string; requestId: string } | undefined {
  return value
    ? { acceptedAt: value.acceptedAt.toString(), requestId: value.requestId }
    : undefined;
}

type NativeField = Omit<
  ProjectionFieldMetadata,
  "totalBytes" | "updatedOrdinal"
> & {
  totalBytes: string;
  updatedOrdinal: string;
};

type AnswerDelivery = NonNullable<
  Awaited<ReturnType<ProjectionRecordReader["answer"]>>
>["delivery"];

function decodeAnswer(text: string): ConversationAnswer {
  return conversationAnswer.parse(
    JSON.parse(text, (_, value: unknown): unknown => {
      if (
        typeof value === "object" &&
        value !== null &&
        "type" in value &&
        value.type === "integer" &&
        "value" in value
      ) {
        return {
          type: value.type,
          value: conversationReadInteger.parse(value.value),
        };
      }
      return value;
    }),
  );
}

const recordReader: ProjectionRecordReader = {
  fields: async (scope) =>
    (await invoke<NativeField[]>("chat_fields", { scope })).map((field) => ({
      field: field.field,
      updatedOrdinal: conversationReadInteger.parse(field.updatedOrdinal),
      totalBytes: conversationReadInteger.parse(field.totalBytes),
    })),
  field: (scope, { field, updatedOrdinal }, offset) =>
    chunk("chat_read_field", {
      read: { scope, field, updatedOrdinal: updatedOrdinal.toString(), offset },
    }),
  answer: async (scope, occurrenceId) => {
    const retained = await invoke<{
      operationId: string;
      delivery: AnswerDelivery;
    } | null>("chat_historical_answer", { scope, occurrenceId });
    if (!retained) {
      return undefined;
    }
    const bytes = await readProjectionBytes((offset) =>
      chunk("chat_read_answer", {
        scope,
        operationId: retained.operationId,
        offset,
      }),
    );
    return {
      value: decodeAnswer(
        new TextDecoder("utf-8", { fatal: true }).decode(bytes),
      ),
      delivery: retained.delivery,
    };
  },
};

type NativeInputReceipt = Omit<InputReceipt, "acceptedAt" | "expiresAt"> & {
  acceptedAt: string | null;
  expiresAt: string | null;
};
type NativeInputReference = {
  receipt: NativeInputReceipt;
  acceptedAt: string;
  target?: { snapshotId?: string };
};
type NativeAttemptStatus = {
  disposition: InputAttemptDisposition;
  acceptance: NativeInputReceipt | null;
};
type NativeInput = {
  reference: NativeInputReference;
  totalBytes: string;
  attachments: NonNullable<MessageProjection["attachments"]>;
};

function inputReference({
  receipt,
  acceptedAt,
  target,
}: NativeInputReference): InputReceipt & {
  acceptedAt: bigint;
  target?: { snapshotId?: string };
} {
  return {
    ...nativeInputReceipt(receipt),
    acceptedAt: conversationReadInteger.parse(acceptedAt),
    target,
  };
}

function nativeInputReceipt(value: NativeInputReceipt): InputReceipt {
  return {
    ...value,
    acceptedAt: value.acceptedAt
      ? conversationReadInteger.parse(value.acceptedAt)
      : undefined,
    expiresAt: value.expiresAt
      ? conversationReadInteger.parse(value.expiresAt)
      : undefined,
  };
}

type DesktopInputAttempt = {
  disposition: InputAttemptDisposition;
  acceptance?: InputReceipt;
};

async function nativeAttempt(
  operation: "chat_read_attempt" | "chat_close_attempt",
  key: InputAttemptKey,
): Promise<{
  disposition: InputAttemptDisposition;
  acceptance?: InputReceipt;
}> {
  const result = await invoke<NativeAttemptStatus>(operation, { key });
  return {
    disposition: result.disposition,
    acceptance: result.acceptance
      ? nativeInputReceipt(result.acceptance)
      : undefined,
  };
}

const projectionReader: ConversationProjectionReader = {
  current,
  inputs: async (scope, before, known) => {
    const page = await invoke<{
      inputs: NativeInput[];
      latest: NativeInputReference | null;
      closedInputs: string[];
    }>("chat_inputs", { scope, before: inputAnchor(before), known });
    return {
      inputs: page.inputs.map((item) => ({
        reference: inputReference(item.reference),
        totalBytes: conversationReadInteger.parse(item.totalBytes),
        attachments: item.attachments,
      })),
      latest: page.latest ? inputReference(page.latest) : undefined,
      closedInputs: page.closedInputs,
    };
  },
  inputStatus: async ({ agentId, conversationId, requestId }) => {
    const status = await invoke<ProjectedInputStatus | null>(
      "chat_input_status",
      { scope: { agentId, conversationId }, requestId },
    );
    return status
      ? {
          ...status,
          insertedNativeMessageId: status.insertedNativeMessageId ?? undefined,
          preparation: status.preparation ?? undefined,
        }
      : undefined;
  },
  readInput: (input) => chunk("chat_read_input", input),
  stopResult: async ({ agentId, conversationId, requestId }) => {
    const value = await invoke<StopReceipt | null>("chat_stop_result", {
      scope: { agentId, conversationId },
      requestId,
    });
    return value
      ? { requestId: value.requestId, observation: value.observation }
      : undefined;
  },
  liveRequests: async (input) =>
    (
      await invoke<
        Array<{
          nativeId: string;
          ordinal: string;
          responderToken: string;
          answerRequestId: string | null;
        }>
      >("chat_live_requests", input)
    ).map((request) => ({
      ...request,
      ordinal: conversationReadInteger.parse(request.ordinal),
      answerRequestId: request.answerRequestId ?? undefined,
    })),
  records: async (scope, before) =>
    (
      await invoke<NativeRecord[]>("chat_records", {
        scope,
        before: recordAnchor(before),
      })
    ).map(record),
  record: (header, metadata) =>
    readProjectionRecord(recordReader, header, metadata),
  latestPlan: async (scope) => {
    const value = await invoke<NativeRecord | null>("chat_latest_plan", {
      scope,
    });
    return value ? record(value) : undefined;
  },
};

interface SendDraft {
  agentId: string;
  conversationId?: string;
  snapshot?: string;
  requestId: string;
  expiresAt?: number;
  text: string;
  uploadIds?: string[];
  retryParent?: InputAttemptKey;
}

type SendResult =
  | { type: "accepted"; receipt: InputReceipt }
  | { type: "rejected"; error: string };

interface RetryDraft {
  agentId: string;
  conversationId: string;
  snapshot?: string;
  originalInputId: string;
  originalRequestId: string;
  requestId: string;
}

interface AnswerReceipt {
  id: string;
  conversationId: string;
  requestId: string;
  responderToken: string;
  delivery: AnswerDelivery;
}

interface StopReceipt {
  conversationId: string;
  target: Native;
  workId: string;
  requestId: string;
  observation: NonNullable<ConversationRegion["stop"]>["observation"];
}

interface ModelTarget {
  conversationId: string;
  native: Native;
  launchOperationId: string;
}

type ModelSpeed = "standard" | "fast" | "ultrafast";
type PermissionMode = "approve_for_me" | "full_access" | "ask_for_approval";

export interface ModelTuning {
  effort?: string;
  speed?: ModelSpeed;
  permission_mode?: PermissionMode;
}

export interface ModelChoice {
  id: string;
  label: string;
  capabilities?: { efforts: string[]; speeds: ModelSpeed[] };
}

export interface NativeModel {
  target: ModelTarget;
  model: ModelChoice | null;
  savedRequestId: string | null;
  options: ModelChoice[] | null;
  recoveryOperationId: string | null;
  tuning: ModelTuning;
  permissionModes: PermissionMode[];
}

export interface ModelReceipt {
  requestId: string;
  model: ModelChoice | null;
  tuning: ModelTuning;
}

type NativePrompt = Omit<InstructionEvidenceView, "createdAt" | "appliedAt"> & {
  createdAt: string;
  appliedAt: string | null;
};

function displayInstant(value: string): number {
  const timestamp = Number(conversationReadInteger.parse(value));
  if (!Number.isSafeInteger(timestamp) || timestamp < 0) {
    throw new Error("Instruction evidence time is invalid");
  }
  return timestamp;
}

export const desktopChat = {
  prepare: (agentId: string): Promise<void> =>
    invoke("chat_prepare", { agentId }),
  current,
  openExternal: (url: string): Promise<void> =>
    invoke("chat_open_external", { url }),
  messages: (input: {
    agentId: string;
    expectedConversationId?: string | null;
    window: ConversationMessageWindow;
    restore?: (region: ConversationMessageRegion) => void;
  }): Promise<ConversationMessageRegion> =>
    readNativeMessages(
      input.agentId,
      input.expectedConversationId,
      input.window,
    ),
  activity: (
    input: Omit<ConversationReadInput, "before" | "known">,
  ): Promise<ConversationRegion> =>
    readProjectedRegion(projectionReader, input, "activity"),
  history: (input: ConversationReadInput): Promise<ConversationRegion> =>
    readProjectedRegion(projectionReader, input, "history"),
  send: async (
    draft: SendDraft,
    requireLive?: () => void,
  ): Promise<SendResult> => {
    requireLive?.();
    const result = await invoke<
      | { type: "accepted"; receipt: NativeInputReceipt }
      | { type: "rejected"; error: string }
    >("chat_send", { draft: { ...draft, independent: true } });
    return result.type === "accepted"
      ? { type: "accepted", receipt: nativeInputReceipt(result.receipt) }
      : result;
  },
  readAttempt: (key: InputAttemptKey): Promise<DesktopInputAttempt> =>
    nativeAttempt("chat_read_attempt", key),
  closeAttempt: (key: InputAttemptKey): Promise<DesktopInputAttempt> =>
    nativeAttempt("chat_close_attempt", key),
  retry: (draft: RetryDraft): Promise<InputReceipt> =>
    invoke("chat_retry_input", { draft }),
  delete: (
    scope: ProjectedInputScope,
    requestId: string,
    inputId: string,
  ): Promise<void> =>
    invoke("chat_delete_input", { scope, requestId, inputId }),
  acceptance: ({
    agentId,
    conversationId,
    requestId,
  }: {
    agentId: string;
    conversationId?: string;
    requestId: string;
  }): Promise<InputReceipt | null> =>
    invoke("chat_input_acceptance", { agentId, conversationId, requestId }),
  resume: (
    agentId: string,
    { id, conversationId, requestId }: InputReceipt,
  ): Promise<void> =>
    invoke("chat_resume_input", {
      scope: { agentId, conversationId },
      inputId: id,
      requestId,
    }),
  answer: ({
    answer,
    ...draft
  }: {
    scope: MessageScope;
    target: Native;
    requestId: string;
    responderToken: string;
    answer: ConversationAnswer;
  }): Promise<AnswerReceipt> =>
    invoke("chat_answer", {
      draft: {
        ...draft,
        answer:
          answer.type === "formAccept" && answer.content
            ? {
                ...answer,
                content: Object.fromEntries(
                  Object.entries(answer.content).map(([key, value]) => [
                    key,
                    value.type === "integer"
                      ? { type: value.type, value: value.value.toString() }
                      : value,
                  ]),
                ),
              }
            : answer,
      },
    }),
  answerResult: (
    scope: MessageScope,
    requestId: string,
  ): Promise<AnswerReceipt | null> =>
    invoke("chat_answer_result", { scope, requestId }),
  stop: (draft: {
    scope: MessageScope;
    target: Native;
    workId: string;
    requestId: string;
  }): Promise<StopReceipt> => invoke("chat_stop", { draft }),
  model: (agentId: string): Promise<NativeModel | null> =>
    invoke("chat_model", { agentId }),
  modelSave: (draft: {
    agentId: string;
    target: ModelTarget;
    requestId: string;
    expectedRequestId?: string;
    modelId?: string;
    tuning: ModelTuning;
  }): Promise<ModelReceipt> => invoke("chat_save_model", { draft }),
  modelResult: (
    agentId: string,
    requestId: string,
  ): Promise<ModelReceipt | null> =>
    invoke("chat_model_result", { agentId, requestId }),
  systemPrompt: async (
    agentId: string,
    conversationId: string,
  ): Promise<InstructionEvidenceView | null> => {
    const value = await invoke<NativePrompt | null>("chat_system_prompt", {
      agentId,
    });
    if (!value) {
      return null;
    }
    if (value.agentId !== agentId || value.conversationId !== conversationId) {
      throw new Error("Instruction evidence owner changed");
    }
    return {
      ...value,
      createdAt: displayInstant(value.createdAt),
      appliedAt:
        value.appliedAt === null ? undefined : displayInstant(value.appliedAt),
    };
  },
};

export const attachmentIpcBytes = 256 * 1024;

export const desktopChatFiles = {
  upload: async (
    agentId: string,
    conversationId: string | undefined,
    file: File,
  ): Promise<{ conversationId: string; uploadId: string }> => {
    const reservation = await invoke<{
      conversationId: string;
      transferId: string;
    }>("chat_begin_upload", {
      draft: {
        agentId,
        conversationId,
        displayName: file.name,
        sizeBytes: file.size,
      },
    });
    const { transferId } = reservation;
    try {
      for (let offset = 0; offset < file.size;) {
        const bytes = await file
          .slice(offset, offset + attachmentIpcBytes)
          .arrayBuffer();
        const next = await invoke<number>("chat_upload_piece", {
          transferId,
          offset,
          content: Array.from(new Uint8Array(bytes)),
        });
        if (next !== offset + bytes.byteLength) {
          throw new Error("Upload offset changed");
        }
        offset = next;
      }
      return {
        conversationId: reservation.conversationId,
        uploadId: await invoke<string>("chat_finish_upload", { transferId }),
      };
    } catch (error) {
      await invoke("chat_cancel_upload", { transferId }).catch(() => undefined);
      throw error;
    }
  },
  forAgent: (agentId: string): NativeAttachmentAccess => ({
    preview: async (
      conversationId: string,
      owner: { messageId: string } | { inputId: string },
      attachmentId: string,
    ): Promise<Blob> => {
      const bytes = await invoke<ArrayBuffer>("chat_preview_file", {
        scope: {
          conversation: { agentId, conversationId },
          ...owner,
          attachmentId,
        },
      });
      return new Blob([bytes], { type: "image/png" });
    },
    probe: async (
      conversationId: string,
      messageId: string,
      attachmentId: string,
    ): ReturnType<NativeAttachmentAccess["probe"]> => {
      const value = await invoke<{
        state: "image" | "file" | "missing" | "unavailable";
        bytes?: number;
      }>("chat_probe_original", {
        scope: {
          conversation: { agentId, conversationId },
          messageId,
          attachmentId,
        },
      });
      return {
        result: value.state === "file" ? ("ready" as const) : value.state,
        bytes: value.bytes,
      };
    },
    open: async (
      conversationId: string,
      messageId: string,
      attachmentId: string,
    ): Promise<Blob> => {
      const bytes = await invoke<ArrayBuffer>("chat_open_original", {
        scope: {
          conversation: { agentId, conversationId },
          messageId,
          attachmentId,
        },
      });
      return new Blob([bytes]);
    },
    save: (
      conversationId: string,
      messageId: string,
      attachmentId: string,
    ): Promise<void> =>
      invoke("chat_save_original", {
        scope: {
          conversation: { agentId, conversationId },
          messageId,
          attachmentId,
        },
      }),
  }),
};

export type ChatOperations = Omit<typeof desktopChat, "prepare" | "resume"> &
  Partial<Pick<typeof desktopChat, "prepare" | "resume">> & {
    supply?: RemoteSupplyOperations;
  };
export type ChatFileOperations = typeof desktopChatFiles;

export interface RemoteSupplyOperations {
  read: () => Promise<SavedHarnessSupply>;
  save: (value: {
    requestId: string;
    expectedRequestId?: string;
    choice: HarnessSupplyChoice;
  }) => Promise<SavedHarnessSupply>;
  result: (requestId: string) => Promise<SavedHarnessSupply | null>;
}
