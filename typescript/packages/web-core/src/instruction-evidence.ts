import { InstructionSourceKind } from "@chapchoo/rpc-client/wire/conversations";
import type { ProjectInstructionEvidence } from "@chapchoo/rpc-client/wire/conversations";

function invalidEvidence(): never {
  throw new Error("Invalid instruction evidence");
}

export type InstructionSourceRole =
  "product" | "function" | "owner" | "execution";
export interface InstructionEvidenceSource {
  role: InstructionSourceRole;
  text: string;
}
export interface InstructionEvidenceView {
  agentId: string;
  conversationId: string;
  operationId: string;
  executionId: string;
  createdAt: number;
  appliedAt?: number;
  sources: InstructionEvidenceSource[];
  document: string;
}
function identity(value: string, invalidResponse: () => never): string {
  return value.length > 0 && value.length <= 128 ? value : invalidResponse();
}
function instant(value: bigint, invalidResponse: () => never): number {
  return value >= 0n && value <= BigInt(Number.MAX_SAFE_INTEGER)
    ? Number(value)
    : invalidResponse();
}
function role(
  value: InstructionSourceKind,
  invalidResponse: () => never,
): InstructionSourceRole {
  switch (value) {
    case InstructionSourceKind.INSTRUCTION_SOURCE_KIND_PRODUCT:
      return "product";
    case InstructionSourceKind.INSTRUCTION_SOURCE_KIND_FUNCTION:
      return "function";
    case InstructionSourceKind.INSTRUCTION_SOURCE_KIND_OWNER:
      return "owner";
    case InstructionSourceKind.INSTRUCTION_SOURCE_KIND_EXECUTION:
      return "execution";
    default:
      return invalidResponse();
  }
}
export function instructionEvidence(
  value: ProjectInstructionEvidence,
  expected: { agentId: string },
  invalidResponse: () => never = invalidEvidence,
): InstructionEvidenceView {
  if (
    value.agentId !== expected.agentId ||
    value.sources.length > 32 ||
    new TextEncoder().encode(value.renderedDocument).length > 32 * 1024
  )
    return invalidResponse();
  const sources = value.sources.map((source) => {
    const sourceRole = role(source.kind, invalidResponse);
    if (new TextEncoder().encode(source.text).length > 32 * 1024)
      return invalidResponse();
    return { role: sourceRole, text: source.text };
  });
  if ((value.appliedAt === undefined) !== (value.appliedTarget === undefined))
    return invalidResponse();
  if (
    value.appliedTarget &&
    (!value.appliedTarget.snapshotId || !value.appliedTarget.nativeSessionId)
  )
    return invalidResponse();
  return {
    agentId: identity(value.agentId, invalidResponse),
    conversationId: identity(value.conversationId, invalidResponse),
    operationId: identity(value.operationId, invalidResponse),
    executionId: identity(value.executionId, invalidResponse),
    createdAt: instant(value.createdAt, invalidResponse),
    appliedAt:
      value.appliedAt === undefined
        ? undefined
        : instant(value.appliedAt, invalidResponse),
    sources,
    document: value.renderedDocument,
  };
}
