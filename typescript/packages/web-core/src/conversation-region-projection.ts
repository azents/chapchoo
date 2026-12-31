import { readProjectionBytes } from "./conversation-projection.js";
import type {
  ConversationChunk,
  ProjectionRecord,
} from "./conversation-projection.js";
import type { ConversationMessageAttachment } from "./conversation-message-types.js";
import type {
  ConversationAnchor,
  ConversationHeader,
  ConversationRecord,
  ConversationRegion,
  ConversationSource,
  InputHistoryAnchor,
  InputObservation,
  InputPreparation,
  InputReceipt,
} from "./conversation-types.js";

export interface ProjectedInputScope {
  agentId: string;
  conversationId: string;
  snapshotId?: string;
}

export interface ProjectedInputStatus {
  receipt: InputReceipt;
  observation: InputObservation;
  preparation?: InputPreparation;
  insertedNativeMessageId?: string;
  needsExecution?: boolean;
  mayHaveBeenDelivered?: boolean;
}

interface InputReference extends InputReceipt {
  acceptedAt: bigint;
  target?: { snapshotId?: string };
}

interface InputPage {
  inputs: {
    reference: InputReference;
    totalBytes: bigint;
    attachments?: ConversationMessageAttachment[];
  }[];
  latest?: InputReference;
  closedInputs: string[];
}

interface ExactInput {
  agentId: string;
  conversationId: string;
  requestId: string;
}

interface LiveRequest {
  nativeId: string;
  ordinal: bigint;
  responderToken: string;
  answerRequestId?: string;
}

export interface ConversationProjectionReader {
  current(agentId: string): Promise<ConversationHeader>;
  inputs(
    scope: ProjectedInputScope,
    before: InputHistoryAnchor | undefined,
    known: string[],
  ): Promise<InputPage>;
  inputStatus(scope: ExactInput): Promise<ProjectedInputStatus | undefined>;
  readInput(input: {
    scope: ProjectedInputScope;
    requestId: string;
    offset: number;
  }): Promise<ConversationChunk>;
  stopResult(scope: ExactInput): Promise<ConversationRegion["stop"]>;
  liveRequests(input: {
    agentId: string;
    conversationId: string;
    target: NonNullable<ConversationHeader["native"]>;
  }): Promise<LiveRequest[]>;
  records(
    source: ConversationSource,
    before?: ConversationAnchor,
  ): Promise<ProjectionRecord[]>;
  record(
    header: ConversationHeader,
    metadata: ProjectionRecord,
  ): Promise<ConversationRecord>;
  latestPlan(source: ConversationSource): Promise<ProjectionRecord | undefined>;
}

export interface ConversationReadInput {
  agentId: string;
  before?: ConversationAnchor;
  expectedSnapshotId?: string;
  expectedConversationId?: string;
  known?: { key: string; updatedOrdinal: bigint }[];
  inputBefore?: InputHistoryAnchor;
  knownInputs?: string[];
  checkInputs?: string[];
  stop?: { requestId: string; conversationId: string; snapshotId: string };
}
export async function readProjectedRegion(
  api: ConversationProjectionReader,
  input: ConversationReadInput,
  surface: "activity" | "history",
): Promise<ConversationRegion> {
  const header = await api.current(input.agentId);
  const sameSource =
    input.expectedSnapshotId === header.source?.snapshotId &&
    input.expectedConversationId === header.conversationId;
  const before = sameSource ? input.before : undefined;
  if (input.expectedSnapshotId !== undefined && !sameSource)
    return { header, records: [], renderedAt: Date.now(), refill: true };
  const inputScope: ProjectedInputScope | undefined = header.conversationId
    ? {
        agentId: input.agentId,
        conversationId: header.conversationId,
        snapshotId: header.source?.snapshotId,
      }
    : undefined;
  const retainedPage =
    inputScope && surface === "activity"
      ? await api.inputs(
          inputScope,
          sameSource ? input.inputBefore : undefined,
          sameSource ? (input.checkInputs ?? []) : [],
        )
      : { inputs: [], latest: undefined, closedInputs: [] };
  const closedInputs = new Set(retainedPage.closedInputs);
  const retained = retainedPage.inputs;
  const inputs: NonNullable<ConversationRegion["inputs"]> = [];
  async function readRetained(item: (typeof retained)[number]): Promise<{
    id: string;
    input?: NonNullable<ConversationRegion["inputs"]>[number];
  }> {
    if (!item.reference || !inputScope)
      throw new Error("Retained input is invalid");
    const receipt = item.reference;
    let status = await api.inputStatus({
      agentId: input.agentId,
      conversationId: receipt.conversationId,
      requestId: receipt.requestId,
    });
    if (status?.receipt.id !== receipt.id) {
      return { id: receipt.id };
    }
    let text: string | undefined;
    if (!(sameSource && input.knownInputs?.includes(receipt.id))) {
      try {
        text = new TextDecoder("utf-8", { fatal: true }).decode(
          await readProjectionBytes(
            (offset) =>
              api.readInput({
                scope: inputScope,
                requestId: receipt.requestId,
                offset,
              }),
            item.totalBytes,
          ),
        );
        // The outgoing body can be consumed or replaced while it is on the
        // wire. Recheck the exact operation before committing the body.
        status = await api.inputStatus({
          agentId: input.agentId,
          conversationId: receipt.conversationId,
          requestId: receipt.requestId,
        });
        if (status?.receipt.id !== receipt.id) {
          return { id: receipt.id };
        }
      } catch (error) {
        const current = await api.inputStatus({
          agentId: input.agentId,
          conversationId: receipt.conversationId,
          requestId: receipt.requestId,
        });
        if (current?.receipt.id !== receipt.id) {
          return { id: receipt.id };
        }
        throw error;
      }
    }
    return {
      id: receipt.id,
      input: {
        id: receipt.id,
        conversationId: receipt.conversationId,
        requestId: receipt.requestId,
        acceptedAt: receipt.acceptedAt,
        expiresAt: receipt.expiresAt,
        lineageId: receipt.lineageId,
        snapshotId: receipt.target?.snapshotId,
        text,
        observation: status.observation,
        preparation: status.preparation,
        ...(item.attachments?.length ? { attachments: item.attachments } : {}),
        insertedNativeMessageId: status.insertedNativeMessageId,
        needsExecution: status.needsExecution,
        mayHaveBeenDelivered: status.mayHaveBeenDelivered,
      },
    };
  }
  const readConcurrency = 4;
  for (let index = 0; index < retained.length; index += readConcurrency) {
    const results = await Promise.all(
      retained.slice(index, index + readConcurrency).map(readRetained),
    );
    for (const result of results) {
      if (result.input) inputs.push(result.input);
      else closedInputs.add(result.id);
    }
  }
  const newest = retainedPage.latest;
  const firstInput = newest
    ? inputs.find((item) => item.id === newest.id)
    : undefined;
  let latestInput: ConversationRegion["latestInput"] = firstInput
    ? {
        requestId: firstInput.requestId,
        observation: firstInput.observation,
        preparation: firstInput.preparation,
      }
    : undefined;
  // The source-qualified latest live operation is independent of history pages.
  if (newest && !firstInput) {
    const status = await api.inputStatus({
      agentId: input.agentId,
      conversationId: newest.conversationId,
      requestId: newest.requestId,
    });
    if (status?.receipt.id !== newest.id) closedInputs.add(newest.id);
    latestInput =
      status?.receipt.id !== newest.id
        ? undefined
        : {
            requestId: newest.requestId,
            observation: status.observation,
            preparation: status.preparation,
          };
  }
  const inputLast = retained.at(-1)?.reference;
  const inputOlder =
    retained.length === 24 && inputLast
      ? { acceptedAt: inputLast.acceptedAt, requestId: inputLast.requestId }
      : undefined;
  const stop =
    input.stop &&
    input.stop.snapshotId === header.source?.snapshotId &&
    input.stop.conversationId === header.conversationId
      ? await api.stopResult({ agentId: input.agentId, ...input.stop })
      : undefined;
  if (!header.source || header.state === "loading") {
    const final = await api.current(input.agentId);
    if (
      final.state !== header.state ||
      final.conversationId !== header.conversationId ||
      final.source?.snapshotId !== header.source?.snapshotId
    )
      throw new Error("Conversation source changed during read");
    return {
      header: final,
      records: [],
      inputs: inputs.reverse(),
      closedInputs: [...closedInputs],
      latestInput,
      inputOlder,
      renderedAt: Date.now(),
    };
  }
  const [live, page, planMetadata] = await Promise.all([
    header.native && header.conversationId
      ? api.liveRequests({
          agentId: input.agentId,
          conversationId: header.conversationId,
          target: header.native,
        })
      : [],
    surface === "history" ? api.records(header.source, before) : [],
    api.latestPlan(header.source),
  ]);
  const region: ProjectionRecord[] =
    surface === "history"
      ? page
      : live
          .map((request): ProjectionRecord => ({
            kind: "request",
            nativeId: request.nativeId,
            anchor: { ordinal: request.ordinal, index: 0n },
            updatedOrdinal: request.ordinal,
          }))
          .sort((left, right) =>
            left.anchor.ordinal > right.anchor.ordinal
              ? -1
              : left.anchor.ordinal < right.anchor.ordinal
                ? 1
                : 0,
          );
  const records: ConversationRecord[] = [];
  for (const metadata of region) {
    const key = `${metadata.kind}:${metadata.nativeId}`;
    // Request authority/answer state can change without a new captured body ordinal.
    if (
      metadata.kind !== "request" &&
      sameSource &&
      input.known?.some(
        (known) =>
          known.key === key && known.updatedOrdinal === metadata.updatedOrdinal,
      )
    )
      continue;
    const record = await api.record(header, metadata);
    const responder = live.find(
      (request) => request.nativeId === metadata.nativeId,
    );
    if (responder && !record.answer)
      record.responder = {
        token: responder.responderToken,
        answerRequestId: responder.answerRequestId,
      };
    records.push(record);
  }
  const latestPlan = planMetadata
    ? await api.record(header, planMetadata)
    : null;
  const final = await api.current(input.agentId);
  if (
    final.source?.snapshotId !== header.source.snapshotId ||
    final.conversationId !== header.conversationId ||
    final.state !== "ready"
  )
    throw new Error("Conversation source changed during read");
  return {
    header: final,
    records: records.reverse(),
    inputs: inputs.reverse(),
    closedInputs: [...closedInputs],
    latestInput,
    inputOlder,
    latestPlan,
    stop,
    before,
    older:
      surface === "history" && region.length === 24
        ? region.at(-1)?.anchor
        : undefined,
    renderedAt: Date.now(),
  };
}
