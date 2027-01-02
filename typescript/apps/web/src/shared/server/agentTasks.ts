import "server-only";
import * as Wire from "@chapchoo/rpc-client/wire/computers";
import { OwnerAllStopRequest } from "@chapchoo/rpc-client/wire/conversations";
import { attempt } from "@chapchoo/web-core/boundary";
import { rpcUnimplemented } from "@chapchoo/web-core/errors";
import { call } from "@chapchoo/web-core/rpc";
import { z } from "zod";
import { procedure, router } from "@/shared/server/trpc";

export const agentTasksRouter = router({
  command: procedure
    .input(
      z
        .object({
          operation: z.enum([
            "list",
            "get",
            "document",
            "activity",
            "work_list",
            "work_history",
            "work_field",
            "work_send",
            "work_stop",
            "work_stop_all",
            "work_get_limit",
            "work_set_limit",
            "work_approvals",
            "work_answer",
          ]),
          payload: z.array(z.number().int().min(0).max(255)).max(65_536),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session
          .authenticated(async (token) => {
            const agents = ctx.backend.agents;
            const bytes = Uint8Array.from(input.payload);
            switch (input.operation) {
              case "list": {
                const response = await call(
                  agents.listTasks.bind(agents),
                  Wire.AgentTaskPageRequest.decode(bytes),
                  token,
                );
                return Array.from(Wire.AgentTaskPage.encode(response).finish());
              }
              case "get": {
                const response = await call(
                  agents.getTask.bind(agents),
                  Wire.AgentTaskRequest.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.AgentTaskDetail.encode(response).finish(),
                );
              }
              case "document": {
                const response = await call(
                  agents.readTaskDocument.bind(agents),
                  Wire.AgentTaskDocumentRequest.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.AgentTaskDocumentChunk.encode(response).finish(),
                );
              }
              case "activity": {
                const response = await call(
                  agents.taskActivity.bind(agents),
                  Wire.AgentTaskActivityRequest.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.AgentTaskActivity.encode(response).finish(),
                );
              }
              case "work_list": {
                const response = await call(
                  agents.listWorkSessions.bind(agents),
                  Wire.WorkSessionListRequest.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.WorkSessionList.encode(response).finish(),
                );
              }
              case "work_history": {
                const response = await call(
                  agents.workSessionHistory.bind(agents),
                  Wire.WorkSessionTimelineRequest.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.WorkSessionTimeline.encode(response).finish(),
                );
              }
              case "work_field": {
                const response = await call(
                  agents.readWorkSessionField.bind(agents),
                  Wire.WorkSessionTimelineMore.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.WorkSessionTimelineField.encode(response).finish(),
                );
              }
              case "work_send": {
                const response = await call(
                  agents.instructWorkSession.bind(agents),
                  Wire.WorkSessionOwnerInstruction.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.WorkSessionInstructionReceipt.encode(response).finish(),
                );
              }
              case "work_stop_all": {
                const api = ctx.backend.conversations;
                await call(
                  api.stopAllWork.bind(api),
                  OwnerAllStopRequest.decode(bytes),
                  token,
                );
                return [];
              }
              case "work_stop": {
                await call(
                  agents.stopWorkSession.bind(agents),
                  Wire.WorkSessionOwnerStop.decode(bytes),
                  token,
                );
                return [];
              }
              case "work_get_limit": {
                const response = await call(
                  agents.getWorkSessionLimit.bind(agents),
                  Wire.AgentRequest.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.WorkSessionLimitStatus.encode(response).finish(),
                );
              }
              case "work_set_limit": {
                const response = await call(
                  agents.setWorkSessionLimit.bind(agents),
                  Wire.WorkSessionOwnerLimit.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.WorkSessionLimitStatus.encode(response).finish(),
                );
              }
              case "work_approvals": {
                const response = await call(
                  agents.workSessionApprovals.bind(agents),
                  Wire.WorkSessionApprovalQuery.decode(bytes),
                  token,
                );
                return Array.from(
                  Wire.WorkSessionLiveApprovals.encode(response).finish(),
                );
              }
              case "work_answer": {
                await call(
                  agents.answerWorkSession.bind(agents),
                  Wire.WorkSessionOwnerAnswer.decode(bytes),
                  token,
                );
                return [];
              }
            }
          })
          .catch((error: unknown) => {
            if (
              (input.operation === "work_list" ||
                input.operation === "work_history" ||
                input.operation === "work_get_limit" ||
                input.operation === "work_approvals") &&
              rpcUnimplemented(error)
            ) {
              return [];
            }
            throw error;
          }),
      ),
    ),
});
