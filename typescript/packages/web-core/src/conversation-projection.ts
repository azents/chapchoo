import { z } from "zod";
import {
  decodeContent,
  decodeDescription,
  decodeLines,
  decodeLocations,
  decodePlan,
  decodeQuestion,
  decodeString,
  decodeToolPayload,
} from "./conversation-decode.js";
import type {
  ConversationAnchor,
  ConversationHeader,
  ConversationRecord,
  ConversationSource,
} from "./conversation-types.js";

export const conversationPieceBytes = 32 * 1024;

export interface ConversationChunk {
  offset: number;
  totalBytes: bigint;
  content: Uint8Array;
}

function concatenate(pieces: Uint8Array[]): Uint8Array {
  const size = pieces.reduce((bytes, piece) => bytes + piece.length, 0);
  const result = new Uint8Array(size);
  let offset = 0;
  for (const piece of pieces) {
    result.set(piece, offset);
    offset += piece.length;
  }
  return result;
}

function terminalBase64(bytes: Uint8Array): string {
  const pieces: string[] = [];
  for (
    let offset = 0;
    offset < bytes.length;
    offset += conversationPieceBytes
  ) {
    pieces.push(
      String.fromCharCode(
        ...bytes.subarray(offset, offset + conversationPieceBytes),
      ),
    );
  }
  return btoa(pieces.join(""));
}

/** Assemble a complete extent only after every checked continuation agrees. */
export async function readProjectionBytes(
  read: (offset: number) => Promise<ConversationChunk>,
  expected?: bigint,
): Promise<Uint8Array> {
  const pieces: Uint8Array[] = [];
  let offset = 0;
  let total = expected;
  for (;;) {
    const chunk = await read(offset);
    total ??= chunk.totalBytes;
    if (
      chunk.offset !== offset ||
      chunk.totalBytes !== total ||
      chunk.content.length > conversationPieceBytes ||
      BigInt(offset + chunk.content.length) > total ||
      total > BigInt(Number.MAX_SAFE_INTEGER)
    )
      throw new Error("Conversation continuation changed");
    if (BigInt(offset) === total) {
      if (chunk.content.length)
        throw new Error("Conversation continuation exceeds its body");
      return concatenate(pieces);
    }
    if (!chunk.content.length)
      throw new Error("Conversation continuation is incomplete");
    pieces.push(chunk.content);
    offset += chunk.content.length;
  }
}

export type ProjectionField =
  | "content"
  | "title"
  | "status"
  | "kind"
  | "locations"
  | "description"
  | "request"
  | "foreground"
  | "toolInput"
  | "toolOutput";

export interface ProjectionRecord {
  kind: ConversationRecord["kind"];
  nativeId: string;
  anchor: ConversationAnchor;
  updatedOrdinal: bigint;
}

interface RecordScope {
  source: ConversationSource;
  kind: ConversationRecord["kind"];
  nativeId: string;
}

export interface ProjectionFieldMetadata {
  field: ProjectionField;
  totalBytes: bigint;
  updatedOrdinal: bigint;
}

export interface ProjectionRecordReader {
  fields(scope: RecordScope): Promise<ProjectionFieldMetadata[]>;
  field(
    scope: RecordScope,
    field: ProjectionFieldMetadata,
    offset: number,
  ): Promise<ConversationChunk>;
  answer(
    source: ConversationSource,
    occurrenceId: string,
  ): Promise<ConversationRecord["answer"]>;
}

export async function readProjectionRecord(
  api: ProjectionRecordReader,
  header: ConversationHeader,
  metadata: ProjectionRecord,
): Promise<ConversationRecord> {
  const source = header.source;
  if (!source) throw new Error("Conversation record is invalid");
  const kind = metadata.kind;
  const record = { source, kind, nativeId: metadata.nativeId };
  const values = new Map<ProjectionField, unknown[]>();
  const initialFields = await api.fields(record);
  for (const field of initialFields) {
    const bytes = await readProjectionBytes(
      (offset) => api.field(record, field, offset),
      field.totalBytes,
    );
    values.set(field.field, decodeLines(bytes));
  }
  const value: ConversationRecord = {
    key: `${kind}:${metadata.nativeId}`,
    kind,
    nativeId: metadata.nativeId,
    anchor: metadata.anchor,
    updatedOrdinal: initialFields.reduce(
      (ordinal, field) =>
        field.updatedOrdinal > ordinal ? field.updatedOrdinal : ordinal,
      metadata.updatedOrdinal,
    ),
    content: (values.get("content") ?? []).map(decodeContent),
    toolInput: decodeToolPayload(values.get("toolInput") ?? []),
    toolOutput: decodeToolPayload(values.get("toolOutput") ?? []),
    title: decodeString(values.get("title") ?? []),
    description: decodeDescription(values.get("description") ?? []),
    status:
      kind === "terminal"
        ? undefined
        : decodeString(values.get("status") ?? []),
    toolKind: decodeString(values.get("kind") ?? []),
    locations: decodeLocations(values.get("locations") ?? []),
  };
  if (kind === "terminal") {
    const pieces = (values.get("content") ?? []).map((item) => {
      const data = z.looseObject({ data: z.string() }).parse(item).data;
      const decoded = atob(data);
      if (btoa(decoded) !== data)
        throw new Error("Terminal output encoding is invalid");
      return Uint8Array.from(decoded, (char) => char.charCodeAt(0));
    });
    const bytes = concatenate(pieces);
    const exit = values.get("status")?.at(-1);
    const status =
      exit === undefined
        ? undefined
        : z
            .looseObject({
              exitCode: z.union([z.bigint(), z.number().int()]).nullish(),
              signal: z.string().nullish(),
            })
            .parse(exit);
    value.terminal = {
      text: new TextDecoder().decode(bytes),
      base64: terminalBase64(bytes),
      exitCode: status?.exitCode ?? undefined,
      signal: status?.signal ?? undefined,
    };
    value.content = [];
  }
  if (kind === "plan") {
    const latest = values.get("content")?.at(-1);
    if (latest !== undefined) value.plan = decodePlan(latest);
    value.content = [];
  }
  if (kind === "request") {
    value.question = decodeQuestion(
      values.get("request")?.at(-1),
      header.native?.nativeSessionId ?? "",
    );
    value.answer = await api.answer(source, metadata.nativeId);
  }
  // Later appends and fields belong to the next poll, but authority stays current.
  await api.fields(record);
  return value;
}
