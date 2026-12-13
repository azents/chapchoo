import { affects, useChanges, useConnected } from "@chapchoo/chat/changes";
import { useComputerActions } from "@chapchoo/chat/containers/useComputerActions";
import * as Wire from "@chapchoo/rpc-client/wire/computers";
import {
  actionNumber,
  computerObservation,
} from "@chapchoo/web-core/computer-observation";
import { useDocumentVisibility } from "@mantine/hooks";
import { useEffect, useRef, useState } from "react";
import { callClient } from "./clientProtocol";
import { connectionError } from "./clientConnections";
import type { ClientScope } from "./clientProtocol";
import type { ComputerView, OwnerAction } from "@chapchoo/web-core/computer";

type State = { computer?: ComputerView; stale: boolean };
interface RemoteComputer extends State {
  actions: ReturnType<typeof useComputerActions>;
  pending: boolean;
  failure?: string;
  refresh: () => void;
}

function computerFor(scope: ClientScope, response: Wire.Agent): ComputerView {
  if (
    !response.computer ||
    response.id !== scope.agentId ||
    response.teamId !== scope.workspaceId
  ) {
    throw new Error("The response did not match this Agent.");
  }
  return computerObservation(response.computer);
}

export function useRemoteComputer(
  scope: ClientScope | undefined,
): RemoteComputer {
  const changes = useChanges();
  const connected = useConnected(changes);
  const [state, setState] = useState<State>({ stale: true });
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string>();
  const [refreshCount, setRefreshCount] = useState(0);
  const visibility = useDocumentVisibility();
  const revision = useRef(0);
  const busy = useRef(false);

  function refresh(): void {
    setRefreshCount((count) => count + 1);
  }

  useEffect(() => {
    if (!scope?.agentId || !scope.agentHandle || visibility !== "visible")
      return;
    const { account, workspaceId, clientApiUrl, requireSignIn, agentHandle } =
      scope;
    const workspace = { account, workspaceId, clientApiUrl, requireSignIn };
    let active = true;
    let reading = false;
    let queued = false;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let delay = 500;
    async function read(owner: ClientScope): Promise<void> {
      clearTimeout(retry);
      if (reading) {
        queued = true;
        return;
      }
      reading = true;
      const version = revision.current;
      try {
        const response = await callClient(
          workspace,
          "get_agent_in_team",
          Wire.TeamAgentRequest,
          Wire.Agent,
          { teamId: workspaceId, handle: agentHandle },
        );
        if (active && !busy.current && revision.current === version) {
          setState({ computer: computerFor(owner, response), stale: false });
          delay = 500;
        }
      } catch {
        if (active && !busy.current && revision.current === version) {
          setState((previous) => ({ ...previous, stale: true }));
          if (!queued && (!changes || changes.connected())) {
            retry = setTimeout(() => {
              if (
                active &&
                !busy.current &&
                (!changes || changes.connected())
              ) {
                void read(owner);
              }
            }, delay);
            delay = Math.min(15_000, delay * 2);
          }
        }
      } finally {
        reading = false;
        if (active && queued) {
          queued = false;
          void read(owner);
        }
      }
    }
    const id = scope.agentId;
    const unsubscribe = changes?.observe((change) => {
      if (change.scope !== "chat" && affects(change, id)) void read(scope);
    });
    void read(scope);
    return (): void => {
      active = false;
      clearTimeout(retry);
      unsubscribe?.();
    };
  }, [changes, refreshCount, scope, visibility]);

  async function submit(
    action: OwnerAction | "force",
    expectedRequestId: string,
  ): Promise<void> {
    if (
      !scope?.agentId ||
      busy.current ||
      state.stale ||
      action === "delete" ||
      action === "force"
    )
      return;
    busy.current = true;
    revision.current += 1;
    setPending(true);
    setFailure(undefined);
    const request = {
      agentId: scope.agentId,
      requestId: crypto.randomUUID(),
      expectedRequestId,
    };
    try {
      const response =
        action === "retryPreparation"
          ? await callClient(
              scope,
              "retry_computer_preparation",
              Wire.PreparationRetryRequest,
              Wire.Agent,
              request,
            )
          : await callClient(
              scope,
              "request_computer_lifecycle",
              Wire.LifecycleRequest,
              Wire.Agent,
              { ...request, action: actionNumber(action) },
            );
      setState({ computer: computerFor(scope, response), stale: false });
      actions.complete();
    } catch (error) {
      setFailure(connectionError(error));
      setState((previous) => ({ ...previous, stale: true }));
    } finally {
      revision.current += 1;
      busy.current = false;
      setPending(false);
      refresh();
    }
  }

  const actions = useComputerActions({
    pending,
    submit: (action, requestId): void => void submit(action, requestId),
    reset: () => setFailure(undefined),
  });
  return {
    ...state,
    stale: state.stale || (!!changes && !connected),
    actions,
    pending,
    failure,
    refresh,
  };
}
