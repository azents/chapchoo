import * as wire from "@chapchoo/rpc-client/wire/computers";

export type TaskOperation =
  "list" | "get" | "document" | "activity" | "execute" | "change";

export type TaskTransport = (
  operation: TaskOperation,
  payload: Uint8Array,
) => Promise<Uint8Array>;

export interface AgentTaskClient {
  list(input: wire.AgentTaskPageRequest): Promise<wire.AgentTaskPage>;
  get(input: wire.AgentTaskRequest): Promise<wire.AgentTaskDetail>;
  document(
    input: wire.AgentTaskDocumentRequest,
  ): Promise<wire.AgentTaskDocumentChunk>;
  activity(
    input: wire.AgentTaskActivityRequest,
  ): Promise<wire.AgentTaskActivity>;
  execute(
    input: wire.AgentTaskExecutionCommand,
  ): Promise<wire.AgentTaskExecutionReceipt>;
  change(input: wire.AgentTaskChange): Promise<wire.AgentTaskChangeReceipt>;
}

export interface AgentTaskSnapshot {
  detail: wire.AgentTaskDetail;
  activity: wire.AgentTaskActivity;
}

export function agentTaskClient(transport: TaskTransport): AgentTaskClient {
  return {
    async list(input) {
      return wire.AgentTaskPage.decode(
        await transport(
          "list",
          wire.AgentTaskPageRequest.encode(input).finish(),
        ),
      );
    },
    async get(input) {
      return wire.AgentTaskDetail.decode(
        await transport("get", wire.AgentTaskRequest.encode(input).finish()),
      );
    },
    async document(input) {
      return wire.AgentTaskDocumentChunk.decode(
        await transport(
          "document",
          wire.AgentTaskDocumentRequest.encode(input).finish(),
        ),
      );
    },
    async activity(input) {
      return wire.AgentTaskActivity.decode(
        await transport(
          "activity",
          wire.AgentTaskActivityRequest.encode(input).finish(),
        ),
      );
    },
    async execute(input) {
      return wire.AgentTaskExecutionReceipt.decode(
        await transport(
          "execute",
          wire.AgentTaskExecutionCommand.encode(input).finish(),
        ),
      );
    },
    async change(input) {
      return wire.AgentTaskChangeReceipt.decode(
        await transport("change", wire.AgentTaskChange.encode(input).finish()),
      );
    },
  };
}

export async function readTaskDocument(
  client: AgentTaskClient,
  task: wire.AgentTaskRequest,
  revision: bigint,
  field: wire.AgentTaskDocumentField,
): Promise<string> {
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let offset = 0;
  let total: number | undefined;
  let text = "";
  while (total === undefined || offset < total) {
    const chunk = await client.document({
      task,
      expectedRevision: revision,
      field,
      offset,
    });
    total ??= chunk.totalBytes;
    if (
      total !== chunk.totalBytes ||
      total > 65536 ||
      offset + chunk.bytes.length > total ||
      (offset < total && !chunk.bytes.length)
    ) {
      throw new Error("Task document changed while it was being read.");
    }
    text += decoder.decode(chunk.bytes, { stream: true });
    offset += chunk.bytes.length;
  }
  return text + decoder.decode();
}
