import { OwnerAllStopRequest } from "@chapchoo/rpc-client/wire/conversations";
import * as wire from "@chapchoo/rpc-client/wire/computers";

export type TaskOperation =
  | "list"
  | "get"
  | "document"
  | "activity"
  | "work_list"
  | "work_history"
  | "work_field"
  | "work_send"
  | "work_stop"
  | "work_stop_all"
  | "work_get_limit"
  | "work_set_limit"
  | "work_approvals"
  | "work_answer";

export type TaskTransport = (
  operation: TaskOperation,
  payload: Uint8Array,
) => Promise<Uint8Array>;

export interface WorkSessionClient {
  list(input: wire.WorkSessionListRequest): Promise<wire.WorkSessionList>;
  history(
    input: wire.WorkSessionTimelineRequest,
  ): Promise<wire.WorkSessionTimeline>;
  instruct(
    input: wire.WorkSessionOwnerInstruction,
  ): Promise<wire.WorkSessionInstructionReceipt>;
  stop(input: wire.WorkSessionOwnerStop): Promise<void>;
  stopAll(input: OwnerAllStopRequest): Promise<void>;
  getLimit(input: wire.AgentRequest): Promise<wire.WorkSessionLimitStatus>;
  setLimit(
    input: wire.WorkSessionOwnerLimit,
  ): Promise<wire.WorkSessionLimitStatus>;
  approvals(
    input: wire.WorkSessionApprovalQuery,
  ): Promise<wire.WorkSessionLiveApprovals>;
  answer(input: wire.WorkSessionOwnerAnswer): Promise<void>;
}

async function completeWorkSessionItem(
  transport: TaskTransport,
  scope: wire.WorkSessionOwnerScope,
  item: wire.WorkSessionTimelineItem,
): Promise<wire.WorkSessionTimelineItem> {
  let instructionText = item.instructionText;
  const fields: wire.WorkSessionTimelineField[] = [];
  for (const field of item.fields) {
    const parts = [field.body];
    let offset = field.body.length;
    while (BigInt(offset) < field.totalBytes) {
      const input = { scope, ordinal: item.ordinal, field: field.name, offset };
      const piece = wire.WorkSessionTimelineField.decode(
        await transport(
          "work_field",
          wire.WorkSessionTimelineMore.encode(input).finish(),
        ),
      );
      const end = offset + piece.body.length;
      if (
        piece.name !== field.name ||
        piece.totalBytes !== field.totalBytes ||
        !piece.body.length ||
        BigInt(end) > field.totalBytes
      ) {
        throw new Error("Work session field changed");
      }
      parts.push(piece.body);
      offset = end;
    }
    let body = field.body;
    if (parts.length > 1) {
      body = new Uint8Array(offset);
      let written = 0;
      for (const part of parts) {
        body.set(part, written);
        written += part.length;
      }
    }
    if (field.name === "INSTRUCTION") {
      instructionText = new TextDecoder().decode(body);
    } else {
      fields.push({ ...field, body });
    }
  }
  return { ...item, instructionText, fields };
}

function workSessionClient(transport: TaskTransport): WorkSessionClient {
  return {
    async list(input) {
      return wire.WorkSessionList.decode(
        await transport(
          "work_list",
          wire.WorkSessionListRequest.encode(input).finish(),
        ),
      );
    },
    async history(input) {
      const scope = input.scope;
      if (!scope) throw new Error("Work session is required");
      const page = wire.WorkSessionTimeline.decode(
        await transport(
          "work_history",
          wire.WorkSessionTimelineRequest.encode(input).finish(),
        ),
      );
      const items = await Promise.all(
        page.items.map((item) =>
          completeWorkSessionItem(transport, scope, item),
        ),
      );
      return { ...page, items };
    },
    async instruct(input) {
      return wire.WorkSessionInstructionReceipt.decode(
        await transport(
          "work_send",
          wire.WorkSessionOwnerInstruction.encode(input).finish(),
        ),
      );
    },
    async stop(input) {
      await transport(
        "work_stop",
        wire.WorkSessionOwnerStop.encode(input).finish(),
      );
    },
    async stopAll(input) {
      await transport(
        "work_stop_all",
        OwnerAllStopRequest.encode(input).finish(),
      );
    },
    async getLimit(input) {
      return wire.WorkSessionLimitStatus.decode(
        await transport(
          "work_get_limit",
          wire.AgentRequest.encode(input).finish(),
        ),
      );
    },
    async setLimit(input) {
      return wire.WorkSessionLimitStatus.decode(
        await transport(
          "work_set_limit",
          wire.WorkSessionOwnerLimit.encode(input).finish(),
        ),
      );
    },
    async approvals(input) {
      return wire.WorkSessionLiveApprovals.decode(
        await transport(
          "work_approvals",
          wire.WorkSessionApprovalQuery.encode(input).finish(),
        ),
      );
    },
    async answer(input) {
      await transport(
        "work_answer",
        wire.WorkSessionOwnerAnswer.encode(input).finish(),
      );
    },
  };
}

export interface AgentTaskClient {
  work?: WorkSessionClient;
  list(input: wire.AgentTaskPageRequest): Promise<wire.AgentTaskPage>;
  get(input: wire.AgentTaskRequest): Promise<wire.AgentTaskDetail>;
  document(
    input: wire.AgentTaskDocumentRequest,
  ): Promise<wire.AgentTaskDocumentChunk>;
  activity(
    input: wire.AgentTaskActivityRequest,
  ): Promise<wire.AgentTaskActivity>;
}

export interface AgentTaskSnapshot {
  detail: wire.AgentTaskDetail;
  activity: wire.AgentTaskActivity;
}

export function agentTaskClient(
  transport: TaskTransport,
): AgentTaskClient & { work: WorkSessionClient } {
  return {
    work: workSessionClient(transport),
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
