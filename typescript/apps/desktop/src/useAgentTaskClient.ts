import { agentTaskClient } from "@chapchoo/chat/agentTaskClient";
import { invoke } from "@tauri-apps/api/core";
import { useMemo } from "react";
import { invokeClient, type ClientScope } from "./clientProtocol";

export function useAgentTaskClient(
  scope?: ClientScope,
): ReturnType<typeof agentTaskClient> {
  return useMemo(
    () =>
      agentTaskClient(async (operation, payload) => {
        const args = { operation, payload: Array.from(payload) };
        const data = scope
          ? await invokeClient<number[]>(scope, "desktop_task_call", args)
          : await invoke<number[]>("desktop_local_task_call", args);
        return Uint8Array.from(data);
      }),
    [scope],
  );
}
