import { agentTaskClient } from "@chapchoo/chat/agentTaskClient";
import { useSearchParams } from "next/navigation";
import { useMemo } from "react";
import { trpc } from "@/shared/rpc/client";
import type { TaskRoute } from "@chapchoo/chat/AgentTasks";

export function useAgentTasksContainer() {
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

  const params = useSearchParams();
  const id = params.get("task");
  const from = params.get("tasks") === "list" ? "list" : "preview";
  const route: TaskRoute = id ? { page: "detail", id, from } : { page: from };
  function navigate(next: TaskRoute, replace = false, report?: string): void {
    const url = new URL(window.location.href);
    url.searchParams.delete("task");
    url.searchParams.delete("tasks");
    if (
      next.page === "list" ||
      (next.page === "detail" && next.from === "list")
    ) {
      url.searchParams.set("tasks", "list");
    }
    if (next.page === "detail") {
      url.searchParams.set("task", next.id);
    }
    url.hash = report ? "message-" + encodeURIComponent(report) : "";
    if (replace) {
      window.history.replaceState(null, "", url);
    } else {
      window.history.pushState(null, "", url);
    }
  }
  return { client, route, navigate };
}
