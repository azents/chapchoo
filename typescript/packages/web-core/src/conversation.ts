import {
  CaptureStatus,
  CodexLaunchFailure,
  ChatActivityKind,
  ConversationWorkTaskStatus,
  Foreground,
  RecordKind,
  RecordField,
  TypedAnswer,
  AnswerDelivery,
  InputOwnership,
  StopState,
  PreparationFreshness,
  SetupFailure,
} from "@chapchoo/rpc-client/wire/conversations";
import { z } from "zod";
import {
  conversationPieceBytes as pieceBytes,
  readProjectionBytes,
  readProjectionRecord,
} from "./conversation-projection.js";
import { readProjectedRegion } from "./conversation-region-projection.js";
import type {
  ProjectionField,
  ProjectionRecord,
} from "./conversation-projection.js";
import type {
  ConversationProjectionReader,
  ConversationReadInput,
  ProjectedInputScope,
} from "./conversation-region-projection.js";
import { decodeHarnessSupply } from "./conversation-supply.js";
import type * as Wire from "@chapchoo/rpc-client/wire/conversations";
import type {
  ConversationAnswer,
  ChatProgress,
  ConversationHeader,
  ConversationRegion,
  ConversationRecord,
  ConversationSource,
  ConversationWorkSummary,
  InputAttemptKey,
  InputReceipt,
  InputObservation,
  InputPreparation,
  FormValue,
} from "./conversation-types.js";

export interface ConversationApi {
  current(
    value: Wire.OwnerConversationRequest,
  ): Promise<Wire.OwnerConversation>;
  records(value: Wire.OwnerRecordsRequest): Promise<Wire.RecordRegion>;
  latestPlan(value: Wire.RecordSource): Promise<Wire.RecordRegion>;
  inputs(value: Wire.OwnerInputsRequest): Promise<Wire.RetainedInputs>;
  readInput(value: Wire.OwnerInputRead): Promise<Wire.FieldChunk>;
  deleteInput(value: Wire.OwnerDeleteInput): Promise<unknown>;
  retryInput(value: Wire.OwnerRetryInput): Promise<Wire.InputAcceptance>;
  fields(value: Wire.OwnerFieldsRequest): Promise<Wire.RecordFields>;
  readField(value: Wire.OwnerFieldRead): Promise<Wire.FieldChunk>;
  liveRequests(value: Wire.OwnerLiveRequests): Promise<Wire.LiveRequestList>;
  requestAnswer(
    value: Wire.OwnerRequestAnswer,
  ): Promise<Wire.OwnerAnswerStatus>;
  readAnswer(value: Wire.OwnerAnswerRead): Promise<Wire.FieldChunk>;
  submitInput(value: Wire.OwnerInputPiece): Promise<Wire.OwnerInputProgress>;
  submitAttachedInput?(
    value: Wire.OwnerAttachedInputPiece,
  ): Promise<Wire.OwnerInputProgress>;
  inputResult(
    value: Wire.OwnerInputResultRequest,
  ): Promise<Wire.OwnerInputStatus>;
  submitIndependentInput(
    value: Wire.OwnerIndependentInputPiece,
  ): Promise<Wire.OwnerInputProgress>;
  readInputAttempt(
    value: Wire.OwnerInputAttemptRead,
  ): Promise<Wire.OwnerInputAttempt>;
  closeInputAttempt(
    value: Wire.OwnerInputAttemptClose,
  ): Promise<Wire.OwnerInputAttempt>;
  submitAnswer(value: Wire.OwnerAnswerPiece): Promise<Wire.OwnerAnswerProgress>;
  answerResult(
    value: Wire.OwnerAnswerResultRequest,
  ): Promise<Wire.OwnerAnswerStatus>;
  stop(value: Wire.OwnerStopRequest): Promise<Wire.StopReceipt>;
  stopResult(
    value: Wire.OwnerStopResultRequest,
  ): Promise<Wire.OptionalStopReceipt>;
}
export function conversationHeader(
  agentId: string,
  value: Wire.OwnerConversation,
): ConversationHeader {
  const c = value.conversation;
  const state =
    !c || c.status === CaptureStatus.CAPTURE_STATUS_NOT_STARTED
      ? "notStarted"
      : c.status === CaptureStatus.CAPTURE_STATUS_LOADING
        ? "loading"
        : c.status === CaptureStatus.CAPTURE_STATUS_READY
          ? "ready"
          : undefined;
  if (!state) throw new Error("Conversation state is invalid");
  const observed = value.observedNative;
  const source = c?.snapshotId
    ? { agentId, conversationId: c.conversationId, snapshotId: c.snapshotId }
    : undefined;
  const native =
    source && c?.nativeSessionId
      ? { snapshotId: source.snapshotId, nativeSessionId: c.nativeSessionId }
      : undefined;
  if (
    observed &&
    (!native ||
      native.snapshotId !== observed.target?.snapshotId ||
      native.nativeSessionId !== observed.target.nativeSessionId)
  )
    throw new Error("Conversation observation changed");
  return {
    agentId,
    conversationId: c?.conversationId,
    state,
    source,
    native,
    appliedSupply: observed?.appliedSupply
      ? decodeHarnessSupply(observed.appliedSupply)
      : undefined,
    preparation: observed?.preparation
      ? {
          freshness:
            observed.preparation.freshness ===
            PreparationFreshness.PREPARATION_FRESHNESS_CURRENT
              ? "current"
              : observed.preparation.freshness ===
                  PreparationFreshness.PREPARATION_FRESHNESS_TRANSIENT_LOOKUP_FAILURE
                ? "cached"
                : z.never().parse(observed.preparation.freshness),
          node: z.string().min(1).max(256).parse(observed.preparation.node),
          adapter: z
            .string()
            .min(1)
            .max(256)
            .parse(observed.preparation.adapter),
          codex: z.string().min(1).max(256).parse(observed.preparation.codex),
        }
      : undefined,
    savedAuthenticationId: value.savedAuthenticationId,
    startup: preparationView(value.startup),
    workspaceMaintenance: value.workspaceMaintenance,
    codexLaunchFailure:
      value.codexLaunchFailure ===
      CodexLaunchFailure.CODEX_LAUNCH_FAILURE_SPAWN_FAILED
        ? "spawnFailed"
        : value.codexLaunchFailure ===
            CodexLaunchFailure.CODEX_LAUNCH_FAILURE_EXECUTABLE_MISSING
          ? "executableMissing"
          : void 0,
    appliedAuthenticationId: observed?.authenticationId,
    foreground: !observed
      ? "unavailable"
      : observed.foreground === Foreground.FOREGROUND_IDLE
        ? "idle"
        : observed.foreground === Foreground.FOREGROUND_REQUIRES_ACTION
          ? "requiresAction"
          : "working",
    workId: observed?.workId,
    progress:
      observed?.workId && observed.foreground === Foreground.FOREGROUND_RUNNING
        ? chatProgress(observed.progress)
        : undefined,
    waitingForInput: value.waitingForInput,
    attachmentUploadAvailable: value.attachmentUploadAvailable,
    work: workSummary(value.work),
  };
}
function chatProgress(
  value: Wire.ChatProgress | undefined,
): ChatProgress | undefined {
  switch (value?.kind) {
    case ChatActivityKind.CHAT_ACTIVITY_KIND_THINKING:
      return { kind: "thinking" };
    case ChatActivityKind.CHAT_ACTIVITY_KIND_COMPUTER:
      return { kind: "computer" };
    case ChatActivityKind.CHAT_ACTIVITY_KIND_WRITING:
      return { kind: "writing" };
    case ChatActivityKind.CHAT_ACTIVITY_KIND_OTHER_BUILTIN:
      return { kind: "otherBuiltin" };
    case ChatActivityKind.CHAT_ACTIVITY_KIND_GIT_HUB:
      return { kind: "github" };
    case ChatActivityKind.CHAT_ACTIVITY_KIND_EXTERNAL:
      return { kind: "external", displayName: value.displayName };
    default:
      return undefined;
  }
}
function workSummary(
  summary: Wire.ConversationWorkSummary | undefined,
): ConversationWorkSummary | undefined {
  if (!summary) return undefined;
  const status = (value: Wire.ConversationWorkTaskStatus) => {
    switch (value) {
      case ConversationWorkTaskStatus.CONVERSATION_WORK_TASK_STATUS_PENDING:
        return "pending";
      case ConversationWorkTaskStatus.CONVERSATION_WORK_TASK_STATUS_IN_PROGRESS:
        return "inProgress";
      case ConversationWorkTaskStatus.CONVERSATION_WORK_TASK_STATUS_COMPLETED:
        return "completed";
      default:
        throw new Error("Conversation Work task status is invalid");
    }
  };
  return {
    id: summary.id,
    title: summary.title,
    tasks: summary.tasks.map((task) => ({
      text: task.text,
      status: status(task.status),
    })),
    waitingForInput: summary.waitingForInput,
  };
}
const kinds: Partial<Record<RecordKind, ConversationRecord["kind"]>> = {
  [RecordKind.RECORD_KIND_USER]: "user",
  [RecordKind.RECORD_KIND_ASSISTANT]: "assistant",
  [RecordKind.RECORD_KIND_THOUGHT]: "thought",
  [RecordKind.RECORD_KIND_TOOL]: "tool",
  [RecordKind.RECORD_KIND_PLAN]: "plan",
  [RecordKind.RECORD_KIND_TERMINAL]: "terminal",
  [RecordKind.RECORD_KIND_REQUEST]: "request",
  [RecordKind.RECORD_KIND_STATE]: "state",
  [RecordKind.RECORD_KIND_NOTICE]: "notice",
};
export async function readConversationBytes(
  read: (offset: number) => Promise<Wire.FieldChunk>,
  expected?: bigint,
): Promise<Uint8Array> {
  return readProjectionBytes(read, expected);
}
const fields: Partial<Record<RecordField, ProjectionField>> = {
  [RecordField.RECORD_FIELD_CONTENT]: "content",
  [RecordField.RECORD_FIELD_TOOL_INPUT]: "toolInput",
  [RecordField.RECORD_FIELD_TOOL_OUTPUT]: "toolOutput",
  [RecordField.RECORD_FIELD_TITLE]: "title",
  [RecordField.RECORD_FIELD_DESCRIPTION]: "description",
  [RecordField.RECORD_FIELD_STATUS]: "status",
  [RecordField.RECORD_FIELD_KIND]: "kind",
  [RecordField.RECORD_FIELD_LOCATIONS]: "locations",
  [RecordField.RECORD_FIELD_REQUEST]: "request",
  [RecordField.RECORD_FIELD_FOREGROUND]: "foreground",
};

export async function readConversationRecord(
  api: ConversationApi,
  header: ConversationHeader,
  metadata: Wire.RecordMetadata,
): Promise<ConversationRecord> {
  const kind = kinds[metadata.kind];
  if (!header.source || !kind || !metadata.anchor)
    throw new Error("Conversation record is invalid");
  const record = {
    source: header.source,
    kind: metadata.kind,
    nativeId: metadata.nativeId,
  };
  return readProjectionRecord(
    {
      fields: async () =>
        (await api.fields(record)).fields.map((field) => {
          const name = fields[field.field];
          if (!name) throw new Error("Conversation record field is invalid");
          return { ...field, field: name };
        }),
      field: (_, field, offset) => {
        const id = Object.entries(fields).find(
          ([, name]) => name === field.field,
        )?.[0];
        if (!id) throw new Error("Conversation record field is invalid");
        return api.readField({
          record,
          field: Number(id),
          updatedOrdinal: field.updatedOrdinal,
          offset,
          length: pieceBytes,
        });
      },
      answer: async (source, occurrenceId) => {
        const retained = (await api.requestAnswer({ source, occurrenceId }))
          .acceptance;
        if (!retained) return undefined;
        const bytes = await readConversationBytes((offset) =>
          api.readAnswer({
            source,
            operationId: retained.id,
            offset,
            length: pieceBytes,
          }),
        );
        return {
          value: decodeAnswer(TypedAnswer.decode(bytes)),
          delivery: answerDelivery(retained.delivery),
        };
      },
    },
    header,
    { ...metadata, kind, anchor: metadata.anchor },
  );
}
function projectedInputScope(scope: ProjectedInputScope): Wire.OwnerInputScope {
  return {
    agentId: scope.agentId,
    conversationId: scope.conversationId,
    target: scope.snapshotId
      ? { snapshotId: scope.snapshotId }
      : { notStarted: {} },
  };
}

function recordProjection(metadata: Wire.RecordMetadata): ProjectionRecord {
  const kind = kinds[metadata.kind];
  if (!kind || !metadata.anchor)
    throw new Error("Conversation record is invalid");
  return { ...metadata, kind, anchor: metadata.anchor };
}

function wireRecord(kind: ProjectionRecord["kind"]): RecordKind {
  const id = Object.entries(kinds).find(([, name]) => name === kind)?.[0];
  if (!id) throw new Error("Conversation record kind is invalid");
  return Number(id);
}

function projectionReader(api: ConversationApi): ConversationProjectionReader {
  return {
    current: async (agentId) =>
      conversationHeader(agentId, await api.current({ agentId })),
    inputs: async (scope, before, knownIds) => {
      const page = await api.inputs({
        scope: projectedInputScope(scope),
        before,
        limit: 24,
        knownIds,
      });
      return {
        inputs: page.inputs.map((input) => {
          if (!input.acceptance) throw new Error("Retained input is invalid");
          return { ...input, reference: input.acceptance };
        }),
        latest: page.latest,
        closedInputs: page.closedIds,
      };
    },
    inputStatus: async (scope) => {
      const status = await api.inputResult(scope);
      return status.acceptance
        ? {
            receipt: status.acceptance,
            observation: inputObservation(status),
            mayHaveBeenDelivered:
              status.failed &&
              status.delivery?.possibleForwarding !== undefined,
            preparation: inputPreparation(status),
            insertedNativeMessageId: status.delivery?.insertedNativeMessageId,
          }
        : undefined;
    },
    readInput: ({ scope, requestId, offset }) =>
      api.readInput({
        scope: projectedInputScope(scope),
        requestId,
        offset,
        length: pieceBytes,
      }),
    stopResult: async ({ agentId, conversationId, requestId }) => {
      const { receipt } = await api.stopResult({
        agentId,
        conversationId,
        requestId,
      });
      return (
        receipt && {
          requestId: receipt.requestId,
          observation: stopObservation(receipt),
        }
      );
    },
    liveRequests: async (input) =>
      (await api.liveRequests(input)).requests.map((value) => {
        if (!value.occurrence)
          throw new Error("Live question occurrence is unavailable");
        return {
          nativeId: value.occurrence.occurrenceId,
          ordinal: value.occurrence.ordinal,
          responderToken: value.responderToken,
          answerRequestId: value.answerRequestId,
        };
      }),
    records: async (source, before) =>
      (await api.records({ source, before, limit: 24 })).records.map(
        recordProjection,
      ),
    latestPlan: async (source) =>
      (await api.latestPlan(source)).records.map(recordProjection)[0],
    record: (header, metadata) =>
      readConversationRecord(api, header, {
        ...metadata,
        kind: wireRecord(metadata.kind),
      }),
  };
}

export type { ConversationReadInput } from "./conversation-region-projection.js";

export function readConversationRegion(
  api: ConversationApi,
  input: ConversationReadInput,
): Promise<ConversationRegion> {
  return readProjectedRegion(projectionReader(api), input, "history");
}
export function readConversationActivity(
  api: ConversationApi,
  input: Omit<ConversationReadInput, "before" | "known">,
): Promise<ConversationRegion> {
  return readProjectedRegion(projectionReader(api), input, "activity");
}

export function encodeAnswer(value: ConversationAnswer): Wire.TypedAnswer {
  switch (value.type) {
    case "permission":
      return { permissionOptionId: value.optionId };
    case "permissionCancel":
      return { permissionCancelled: {} };
    case "formDecline":
      return { formDecline: {} };
    case "formCancel":
      return { formCancel: {} };
    case "formAccept":
      return {
        formAccept: {
          content:
            value.content === undefined
              ? undefined
              : {
                  fields: Object.entries(value.content).map(
                    ([name, value]) => ({ name, value: encodeValue(value) }),
                  ),
                },
        },
      };
  }
}
function encodeValue(value: FormValue): Wire.AnswerValue {
  switch (value.type) {
    case "text":
      return { text: value.value };
    case "integer":
      return { integer: value.value };
    case "number":
      return { number: value.value };
    case "boolean":
      return { boolean: value.value };
    case "strings":
      return { strings: { values: value.value } };
  }
}
export function decodeAnswer(value: Wire.TypedAnswer): ConversationAnswer {
  if (value.permissionOptionId !== undefined)
    return { type: "permission", optionId: value.permissionOptionId };
  if (value.permissionCancelled !== undefined)
    return { type: "permissionCancel" };
  if (value.formDecline !== undefined) return { type: "formDecline" };
  if (value.formCancel !== undefined) return { type: "formCancel" };
  if (value.formAccept) {
    const content = new Map<string, FormValue>();
    for (const field of value.formAccept.content?.fields ?? []) {
      const v = field.value;
      if (!v || content.has(field.name))
        throw new Error("Retained answer is invalid");
      if (v.text !== undefined)
        content.set(field.name, { type: "text", value: v.text });
      else if (v.integer !== undefined)
        content.set(field.name, { type: "integer", value: v.integer });
      else if (v.number !== undefined)
        content.set(field.name, { type: "number", value: v.number });
      else if (v.boolean !== undefined)
        content.set(field.name, { type: "boolean", value: v.boolean });
      else if (v.strings !== undefined)
        content.set(field.name, { type: "strings", value: v.strings.values });
      else throw new Error("Retained answer value is invalid");
    }
    return value.formAccept.content === undefined
      ? { type: "formAccept" }
      : { type: "formAccept", content: Object.fromEntries(content) };
  }
  throw new Error("Retained answer is missing");
}
export function answerDelivery(
  value: AnswerDelivery,
): "accepted" | "possible" | "delivered" | "rejected" {
  switch (value) {
    case AnswerDelivery.ANSWER_DELIVERY_ACCEPTED:
      return "accepted";
    case AnswerDelivery.ANSWER_DELIVERY_POSSIBLE_FORWARDING:
      return "possible";
    case AnswerDelivery.ANSWER_DELIVERY_RESPONDER_ACCEPTED:
      return "delivered";
    case AnswerDelivery.ANSWER_DELIVERY_REJECTED:
      return "rejected";
    default:
      throw new Error("Answer delivery is invalid");
  }
}
export async function submitConversationInput(
  api: ConversationApi,
  value: {
    agentId: string;
    conversationId?: string;
    snapshotId?: string;
    requestId: string;
    text: string;
    uploadIds?: string[];
  },
): Promise<InputReceipt> {
  const content = new TextEncoder().encode(value.text);
  if (!value.text.trim() || value.text.includes("\0"))
    throw new Error("Conversation input is invalid");
  const uploadIds = value.uploadIds?.slice() ?? [];
  const submitAttached = api.submitAttachedInput?.bind(api);
  if (uploadIds.length && (!submitAttached || !value.conversationId)) {
    throw new Error("Attachment Send is unavailable");
  }
  for (let offset = 0; offset < content.length; offset += pieceBytes) {
    const piece = content.subarray(offset, offset + pieceBytes);
    const input: Wire.OwnerInputPiece = {
      agentId: value.agentId,
      conversationId: value.conversationId,
      requestId: value.requestId,
      target: value.snapshotId
        ? { snapshotId: value.snapshotId }
        : { notStarted: {} },
      totalBytes: content.length,
      offset,
      content: piece,
    };
    const progress = uploadIds.length
      ? await submitAttached?.({ piece: input, uploadIds })
      : await api.submitInput(input);
    if (!progress) {
      throw new Error("Attachment Send is unavailable");
    }
    if (progress.accepted && offset + piece.length === content.length)
      return {
        requestId: progress.accepted.requestId,
        conversationId: progress.accepted.conversationId,
        id: progress.accepted.id,
      };
    if (progress.uploading?.nextOffset !== offset + piece.length)
      throw new Error("Conversation input acceptance is uncertain");
  }
  throw new Error("Conversation input acceptance is uncertain");
}
export function independentInputKey({
  agentId,
  conversationId,
  requestId,
}: InputAttemptKey): Wire.OwnerInputAttemptKey {
  return { agentId, conversationId, requestId };
}

export function independentInputTarget(snapshotId?: string): Wire.InputTarget {
  return snapshotId ? { snapshotId } : { notStarted: {} };
}

export function inputReceipt(receipt: Wire.InputAcceptance): InputReceipt {
  return {
    id: receipt.id,
    requestId: receipt.requestId,
    conversationId: receipt.conversationId,
    acceptedAt: receipt.acceptedAt,
    expiresAt: receipt.expiresAt,
    lineageId: receipt.lineageId,
  };
}

export async function submitIndependentConversationInput(
  api: Pick<ConversationApi, "submitIndependentInput">,
  value: InputAttemptKey & {
    text: string;
    uploadIds?: string[];
    retryParent?: InputAttemptKey;
    expiresAt?: number;
  },
  requireLive = (): void => {},
): Promise<InputReceipt> {
  const content = new TextEncoder().encode(value.text);
  if (
    !value.text.trim() ||
    value.text.includes("\0") ||
    content.length > 16 * 1024 * 1024
  ) {
    throw new Error("Conversation input is invalid");
  }
  const parent = value.retryParent;
  const expiresAt = value.expiresAt ?? Date.now() + 30_000;
  for (let offset = 0; offset < content.length; offset += pieceBytes) {
    requireLive();
    if (Date.now() >= expiresAt) throw new Error("Chat draft deadline elapsed");
    const bytes = content.subarray(offset, offset + pieceBytes);
    const end = offset + bytes.length;
    const progress = await api.submitIndependentInput({
      piece: {
        ...independentInputKey(value),
        target: independentInputTarget(value.snapshotId),
        totalBytes: content.length,
        offset,
        content: bytes,
      },
      uploadIds: value.uploadIds ?? [],
      retryParent: parent && independentInputKey(parent),
      retryParentOperationId: parent?.operationId,
      retryParentTarget: parent && independentInputTarget(parent.snapshotId),
    });
    if (progress.accepted) {
      const receipt = progress.accepted;
      if (
        end !== content.length ||
        receipt.requestId !== value.requestId ||
        !receipt.id ||
        !receipt.expiresAt ||
        !receipt.lineageId ||
        (value.conversationId &&
          receipt.conversationId !== value.conversationId)
      ) {
        throw new Error("Conversation input acceptance is invalid");
      }
      return inputReceipt(receipt);
    }
    if (progress.uploading?.nextOffset !== end) {
      throw new Error("Conversation input acceptance is unavailable");
    }
  }
  throw new Error("Conversation input acceptance is unavailable");
}

export async function submitConversationAnswer(
  api: ConversationApi,
  value: {
    source: ConversationSource;
    target: Wire.NativeTarget;
    responderToken: string;
    requestId: string;
    answer: ConversationAnswer;
  },
): Promise<{ id: string; delivery: ReturnType<typeof answerDelivery> }> {
  const content = TypedAnswer.encode(encodeAnswer(value.answer)).finish();
  for (let offset = 0; offset < content.length; offset += pieceBytes) {
    const piece = content.subarray(offset, offset + pieceBytes);
    const progress = await api.submitAnswer({
      agentId: value.source.agentId,
      conversationId: value.source.conversationId,
      requestId: value.requestId,
      target: value.target,
      responderToken: value.responderToken,
      totalBytes: content.length,
      offset,
      content: piece,
    });
    if (progress.accepted && offset + piece.length === content.length)
      return {
        id: progress.accepted.id,
        delivery: answerDelivery(progress.accepted.delivery),
      };
    if (progress.uploading?.nextOffset !== offset + piece.length)
      throw new Error("Conversation answer acceptance is uncertain");
  }
  throw new Error("Conversation answer acceptance is uncertain");
}
export function inputObservation(
  value: Wire.OwnerInputStatus,
): InputObservation {
  if (value.failed) return "failed";
  if (!value.acceptance) throw new Error("Input acceptance is missing");
  if (
    value.delivery?.failed !== undefined ||
    value.preparation?.failed !== undefined
  )
    return "failed";
  if (value.delivery?.insertedNativeMessageId !== undefined) return "inserted";
  if (value.delivery?.steered !== undefined) return "steered";
  if (
    value.ownership === InputOwnership.INPUT_OWNERSHIP_NOT_OBSERVED_HERE ||
    value.delivery?.possibleForwarding !== undefined
  )
    return "accepted";
  if (value.preparation?.possibleForwarding !== undefined) return "preparing";
  return "accepted";
}
export function inputPreparation(
  value: Wire.OwnerInputStatus,
): InputPreparation | undefined {
  if (!value.acceptance) return undefined;
  return preparationView(value.preparation);
}
function preparationView(
  preparation: Wire.InputPreparation | undefined,
): InputPreparation | undefined {
  if (!preparation) return undefined;
  if (preparation.failed !== undefined) {
    const reasons: Partial<
      Record<number, Extract<InputPreparation, { type: "failed" }>["reason"]>
    > = {
      [SetupFailure.SETUP_FAILURE_NOT_ADMITTED]: "notAdmitted",
      [SetupFailure.SETUP_FAILURE_BEFORE_NATIVE_LAUNCH]: "launchFailed",
      [SetupFailure.SETUP_FAILURE_NATIVE_REJECTED]: "nativeRejected",
      [SetupFailure.SETUP_FAILURE_SOURCE_UNAVAILABLE]: "sourceUnavailable",
      [SetupFailure.SETUP_FAILURE_RETIREMENT_UNKNOWN]: "retirementUnknown",
    };
    const reason = reasons[preparation.failed];
    if (!reason) throw new Error("Input preparation failure is invalid");
    return { type: "failed", reason };
  }
  if (preparation.sessionReady) return { type: "ready" };
  if (preparation.possibleForwarding !== undefined)
    return { type: "preparing" };
  return undefined;
}
export function stopObservation(
  value: Wire.StopReceipt,
): NonNullable<ConversationRegion["stop"]>["observation"] {
  if (value.state === StopState.STOP_STATE_CANCEL_PUBLISHED) return "published";
  if (value.state === StopState.STOP_STATE_REJECTED) return "rejected";
  if (value.state === StopState.STOP_STATE_POSSIBLE_FORWARDING)
    return "pending";
  throw new Error("Invalid stop receipt state");
}
