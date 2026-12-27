import { agentTaskClient } from "@chapchoo/chat/agentTaskClient";
import { useAuth } from "@chapchoo/web-core/auth-context";
import { useDisplay } from "@chapchoo/web-core/display-context";
import { agentChatPath, agentPath } from "@chapchoo/web-core/workspace";
import { useLocale } from "next-intl";
import { useRouter } from "next/navigation";
import { useMemo } from "react";
import { trpc } from "@/shared/rpc/client";
import { requestError } from "@/shared/rpc/request-error";
import { retainTaskContext } from "../chat/containers/conversationTaskContext";
import type { InitialAgentTasks } from "../server/loadAgentTasks";
import type { TaskChatFocus } from "@chapchoo/chat/AgentTasks";

interface AgentTasksInput {
  initial: InitialAgentTasks;
  basePath: string;
  teamHandle: string;
  selected?: string;
}

export function useAgentTasksContainer({
  initial,
  basePath,
  teamHandle,
  selected,
}: AgentTasksInput) {
  const locale = useLocale();
  const { value: display } = useDisplay();
  const { state } = useAuth();
  const router = useRouter();
  const { client: rpc } = trpc.useUtils();
  const client = useMemo(
    () =>
      agentTaskClient(async (operation, payload) =>
        Uint8Array.from(
          await rpc.computers.tasks.command.mutate({
            operation,
            payload: Array.from(payload),
          }),
        ),
      ),
    [rpc],
  );
  const profile = agentPath(basePath, teamHandle, initial.agent.handle);
  const chat = agentChatPath(basePath, teamHandle, initial.agent.handle);
  const href = `${profile}/tasks`;
  return {
    authorized:
      state.type === "AUTHENTICATED" && state.user.id === initial.ownerId,
    initial,
    client,
    selected,
    profile,
    locale,
    timeZone: display.timeZone,
    rejected: (error: unknown) => requestError(error) === "rejected",
    select: (taskId?: string) => {
      router.push(taskId ? `${href}?task=${encodeURIComponent(taskId)}` : href);
    },
    openAgentChat: () => router.push(chat),
    openChat: (context: TaskChatFocus) => {
      if (!context.reportId && !context.history) {
        retainTaskContext(initial.draftScope, context);
      }
      router.push(
        context.reportId
          ? `${chat}#message-${encodeURIComponent(context.reportId)}`
          : context.history
            ? `${chat}?taskHistory=1`
            : chat,
      );
    },
  };
}
