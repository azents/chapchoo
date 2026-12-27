"use client";
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { AgentTasks } from "./components/AgentTasks";
import { useAgentTasksContainer } from "./containers/useAgentTasksContainer";

export const AgentTasksPage = createReactContainer(
  "AgentTasksPage",
  useAgentTasksContainer,
  AgentTasks,
);
