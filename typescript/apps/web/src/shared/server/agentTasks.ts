import "server-only";
import * as Wire from "@chapchoo/rpc-client/wire/computers";
import { attempt } from "@chapchoo/web-core/boundary";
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
            "execute",
            "change",
          ]),
          payload: z.array(z.number().int().min(0).max(255)).max(65_536),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) => {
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
              return Array.from(Wire.AgentTaskDetail.encode(response).finish());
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
            case "execute": {
              const response = await call(
                agents.controlTaskExecution.bind(agents),
                Wire.AgentTaskExecutionCommand.decode(bytes),
                token,
              );
              return Array.from(
                Wire.AgentTaskExecutionReceipt.encode(response).finish(),
              );
            }
            case "change": {
              const response = await call(
                agents.changeTask.bind(agents),
                Wire.AgentTaskChange.decode(bytes),
                token,
              );
              return Array.from(
                Wire.AgentTaskChangeReceipt.encode(response).finish(),
              );
            }
          }
        }),
      ),
    ),
});
