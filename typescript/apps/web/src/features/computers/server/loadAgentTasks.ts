import "server-only";
import { RpcFailure } from "@chapchoo/web-core/errors";
import { call } from "@chapchoo/web-core/rpc";
import { notFound, redirect } from "next/navigation";
import { getConfig, getLoginRedirect } from "@/config";
import { getBackend } from "@/shared/server/backend";
import { readPageScope } from "@/shared/server/identity";
import { loadAgents } from "./loadAgents";
import type { InitialAgents } from "../types";
import type { AgentTaskSnapshot } from "@chapchoo/chat/agentTaskClient";
import type { AgentTaskPage } from "@chapchoo/rpc-client/wire/computers";

type Agent = Extract<InitialAgents, { type: "detail" }>["agent"];

export type InitialAgentTasks = {
  agent: Agent;
  ownerId: string;
  draftScope: string;
} & (
  | { kind: "list"; page: AgentTaskPage }
  | { kind: "detail"; snapshot: AgentTaskSnapshot }
);

export async function loadAgentTasks(
  agentHandle: string,
  teamHandle: string,
  taskId?: string,
): Promise<InitialAgentTasks> {
  const current = await loadAgents(agentHandle, "", teamHandle);
  if (current.type !== "detail") {
    notFound();
  }
  if (taskId && taskId.length > 128) {
    notFound();
  }
  const { agent } = current;
  const scope = await readPageScope();
  const owner = await scope.identity();
  if (!owner) {
    redirect(getLoginRedirect());
  }
  const taskContext = {
    agent,
    ownerId: owner.id,
    draftScope: JSON.stringify([current.identity, current.teamId, agent.id]),
  };
  const { agents } = getBackend(getConfig());
  try {
    return await scope.read(async (token): Promise<InitialAgentTasks> => {
      if (!taskId) {
        const page = await call(
          agents.listTasks.bind(agents),
          { agentId: agent.id, limit: 30 },
          token,
        );
        return { ...taskContext, kind: "list", page };
      }
      const task = { agentId: agent.id, taskId };
      const [detail, activity] = await Promise.all([
        call(agents.getTask.bind(agents), task, token),
        call(agents.taskActivity.bind(agents), { task, limit: 5 }, token),
      ]);
      return { ...taskContext, kind: "detail", snapshot: { detail, activity } };
    });
  } catch (error) {
    if (
      error instanceof RpcFailure &&
      error.reason === "DOMAIN_REASON_INVALID_SESSION"
    ) {
      redirect(getLoginRedirect());
    }
    if (
      error instanceof RpcFailure &&
      error.reason !== null &&
      [
        "DOMAIN_REASON_NOT_FOUND",
        "DOMAIN_REASON_INVALID_INPUT",
        "DOMAIN_REASON_FORBIDDEN",
      ].includes(error.reason)
    ) {
      notFound();
    }
    throw error;
  }
}
