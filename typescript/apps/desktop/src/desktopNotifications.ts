import {
  AgentNotificationState,
  AdvanceReadPositionRequest,
  NotificationStatePage,
  NotificationStateRequest,
  SetAgentMuteRequest,
} from "@chapchoo/rpc-client/wire/conversations";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { callClient } from "./clientProtocol";
import type { AccountChanges } from "@chapchoo/chat/changes";
import type { AccountKey } from "./clientConnections";
import type { ClientScope } from "./clientProtocol";

interface DesktopNotificationOperations {
  read: (request: NotificationStateRequest) => Promise<NotificationStatePage>;
  advance: (
    request: AdvanceReadPositionRequest,
  ) => Promise<AgentNotificationState>;
  mute: (muted: boolean, agentId: string) => Promise<AgentNotificationState>;
}

export interface DesktopWorkspaceNotifications {
  states: Map<string, AgentNotificationState>;
  total: bigint;
}

export async function inactiveAccountUnreadTotal(
  account: AccountKey,
  clientApiUrl: string,
): Promise<bigint> {
  return BigInt(
    await invoke<string>("desktop_client_unread_total", {
      account,
      clientApiUrl,
    }),
  );
}

export function desktopNotifications(
  scope?: ClientScope,
): DesktopNotificationOperations {
  async function call<Input, Result>(
    operation: string,
    requestType: { encode: (input: Input) => { finish: () => Uint8Array } },
    responseType: { decode: (data: Uint8Array) => Result },
    input: Input,
  ): Promise<Result> {
    if (scope)
      return callClient(scope, operation, requestType, responseType, input);
    const payload = Array.from(requestType.encode(input).finish());
    const reply = await invoke<number[]>("desktop_local_notification_state", {
      operation,
      payload,
    });
    return responseType.decode(Uint8Array.from(reply));
  }

  return {
    read: (request): Promise<NotificationStatePage> =>
      call(
        "read_notification_state",
        NotificationStateRequest,
        NotificationStatePage,
        request,
      ),
    advance: (request): Promise<AgentNotificationState> =>
      call(
        "advance_read_position",
        AdvanceReadPositionRequest,
        AgentNotificationState,
        request,
      ),
    mute: (muted, agentId): Promise<AgentNotificationState> =>
      call("set_agent_mute", SetAgentMuteRequest, AgentNotificationState, {
        agentId,
        muted,
      }),
  };
}

export async function workspaceNotificationStates(
  scope?: ClientScope,
): Promise<DesktopWorkspaceNotifications> {
  const api = desktopNotifications(scope);
  const states = new Map<string, AgentNotificationState>();
  const cursors = new Set<string>();
  let afterAgentId: string | undefined;
  let total = 0n;
  do {
    const page = await api.read({
      teamId: scope?.workspaceId,
      afterAgentId,
      limit: 100,
    });
    for (const agent of page.agents) states.set(agent.agentId, agent);
    total = page.unreadTotal;
    afterAgentId = page.nextAgentId;
    if (afterAgentId && cursors.has(afterAgentId)) {
      throw new Error("The server returned an invalid notification cursor.");
    }
    if (afterAgentId) cursors.add(afterAgentId);
  } while (afterAgentId);
  return { states, total };
}

export function useDesktopNotifications<Result>(
  scope: ClientScope | undefined,
  changes: AccountChanges | null,
  enabled: boolean,
  read: () => Promise<Result>,
): { value: Result | undefined; refresh: () => void } {
  const [snapshot, setSnapshot] = useState<{
    read: typeof read;
    value: Result;
  }>();
  const refreshRef = useRef<() => void>(() => {});
  const refresh = useCallback(() => refreshRef.current(), []);
  useEffect(() => {
    if (!enabled) return;
    let current = true;
    let pending = false;
    let trailing = false;
    let failures = 0;
    let retry: ReturnType<typeof setTimeout> | undefined;
    const reload = (): void => {
      if (!current) return;
      clearTimeout(retry);
      if (pending) {
        trailing = true;
        return;
      }
      pending = true;
      void read()
        .then((value) => {
          if (!current) return;
          failures = 0;
          setSnapshot({ read, value });
        })
        .catch(() => {
          if (!current) return;
          if (failures < 3) {
            retry = setTimeout(reload, 500 * 2 ** failures);
            failures += 1;
          } else {
            setSnapshot(undefined);
          }
        })
        .finally(() => {
          pending = false;
          if (trailing) {
            trailing = false;
            reload();
          }
        });
    };
    const refreshObserved = (): void => {
      failures = 0;
      reload();
    };
    refreshRef.current = refreshObserved;
    const unwatch = changes?.observe((change) => {
      if (
        change.scope === "chat" ||
        change.scope === "ready" ||
        change.scope === "agent" ||
        change.scope === "account"
      )
        refreshObserved();
    });
    const localListener = scope
      ? undefined
      : listen("local-notification-change", refreshObserved);
    void localListener?.then(reload).catch(() => undefined);
    reload();
    return (): void => {
      current = false;
      clearTimeout(retry);
      unwatch?.();
      void localListener?.then((stop) => stop()).catch(() => undefined);
    };
  }, [changes, enabled, read, scope]);
  return {
    value: enabled && snapshot?.read === read ? snapshot.value : undefined,
    refresh,
  };
}
