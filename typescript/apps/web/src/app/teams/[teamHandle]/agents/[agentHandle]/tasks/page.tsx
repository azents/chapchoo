import { getPublicConfig } from "@/config";
import { AgentTasksPage } from "@/features/computers/AgentTasksPage";
import { loadAgentTasks } from "@/features/computers/server/loadAgentTasks";
import type { ReactElement } from "react";

export default async function Page({
  params,
  searchParams,
}: {
  params: Promise<{ teamHandle: string; agentHandle: string }>;
  searchParams: Promise<{ task?: string }>;
}): Promise<ReactElement> {
  const { teamHandle, agentHandle } = await params;
  const { task } = await searchParams;
  const initial = await loadAgentTasks(agentHandle, teamHandle, task);
  return (
    <AgentTasksPage
      initial={initial}
      basePath={getPublicConfig().publicBasePath}
      teamHandle={teamHandle}
      selected={task}
    />
  );
}
