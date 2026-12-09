import { useCallback, useEffect, useRef, useState } from "react";
import {
  clientConnections,
  connectionError,
  connectionErrorKind,
} from "./clientConnections";
import type {
  AccountKey,
  ConnectionAccount,
  ServerConnection,
  Workspace,
} from "./clientConnections";

type WorkspaceState =
  | { kind: "opening" }
  | { kind: "unavailable"; reason: string; message: string }
  | { kind: "ready"; workspaces: Workspace[] };

export interface ActiveConnection {
  key: AccountKey;
  serverName: string;
  account: ConnectionAccount;
  workspaceId: string | null;
  state: WorkspaceState;
}

interface WorkspaceRead {
  key: AccountKey;
  state: WorkspaceState;
}

interface ClientContext {
  connections: ServerConnection[];
  connectionsError: string | null;
  statuses: ReadonlyMap<string, ConnectionStatus>;
  active: ActiveConnection | null;
  savingWorkspace: boolean;
  select: (key: AccountKey | null) => void;
  retryWorkspaceRead: () => void;
  requireSignIn: (key: AccountKey) => void;
  chooseWorkspace: (key: AccountKey, workspaceId: string) => Promise<void>;
  refreshConnections: () => Promise<void>;
  completeLogin: (key: AccountKey) => Promise<void>;
  remove: (
    installationAddress: string,
    accountId: string | null,
  ) => Promise<void>;
}

export type ConnectionStatus = "available" | "sign_in_required" | "unavailable";

export function accountIdentity(key: AccountKey): string {
  return JSON.stringify([key.installationAddress, key.accountId]);
}

export function sameAccount(first: AccountKey, second: AccountKey): boolean {
  return (
    first.installationAddress === second.installationAddress &&
    first.accountId === second.accountId
  );
}

export function useClientContext(enabled: boolean): ClientContext {
  const [connections, setConnections] = useState<ServerConnection[]>([]);
  const [connectionsError, setConnectionsError] = useState<string | null>(null);
  const [selection, setSelection] = useState<AccountKey | null>(null);
  const [statuses, setStatuses] = useState<Map<string, ConnectionStatus>>(
    () => new Map(),
  );
  const [read, setRead] = useState<WorkspaceRead | null>(null);
  const [reload, setReload] = useState(0);
  const [savingWorkspace, setSavingWorkspace] = useState(false);
  const generations = useRef({ read: 0, list: 0 });
  const selectedKey = useRef<AccountKey | null>(null);

  const refreshConnections = useCallback(async (): Promise<void> => {
    const generation = ++generations.current.list;
    try {
      const known = await clientConnections.list();
      if (generation === generations.current.list) {
        setConnections(known);
        setConnectionsError(null);
      }
    } catch (error) {
      if (generation === generations.current.list) {
        setConnectionsError(connectionError(error));
      }
    }
  }, []);

  useEffect(() => {
    if (!enabled) return;
    const lifetime = generations.current;
    void refreshConnections();
    return (): void => {
      ++lifetime.list;
    };
  }, [enabled, refreshConnections]);

  useEffect(() => {
    if (!selection) return;
    const lifetime = generations.current;
    const generation = ++lifetime.read;
    void clientConnections.workspaces(selection).then(
      (workspaces) => {
        if (generation === lifetime.read) {
          setRead({ key: selection, state: { kind: "ready", workspaces } });
          setStatuses((current) =>
            new Map(current).set(accountIdentity(selection), "available"),
          );
        }
      },
      (error: unknown) => {
        if (generation === lifetime.read) {
          const reason = connectionErrorKind(error);
          setRead({
            key: selection,
            state: {
              kind: "unavailable",
              reason,
              message: connectionError(error),
            },
          });
          const status =
            reason === "sign_in_required" ? "sign_in_required" : "unavailable";
          setStatuses((current) =>
            new Map(current).set(accountIdentity(selection), status),
          );
        }
      },
    );
    return (): void => {
      ++lifetime.read;
    };
  }, [selection, reload]);

  function select(key: AccountKey | null): void {
    if (key && selectedKey.current && sameAccount(key, selectedKey.current))
      return;
    selectedKey.current = key;
    ++generations.current.read;
    setSavingWorkspace(false);
    setRead(null);
    setSelection(key);
  }

  const requireSignIn = useCallback((key: AccountKey): void => {
    if (!selectedKey.current || !sameAccount(key, selectedKey.current)) return;
    ++generations.current.read;
    setSavingWorkspace(false);
    setRead({
      key,
      state: {
        kind: "unavailable",
        reason: "sign_in_required",
        message: connectionError("sign_in_required"),
      },
    });
    setStatuses((current) =>
      new Map(current).set(accountIdentity(key), "sign_in_required"),
    );
  }, []);

  function retryWorkspaceRead(): void {
    ++generations.current.read;
    setSavingWorkspace(false);
    setRead(null);
    setReload((count) => count + 1);
  }

  async function chooseWorkspace(
    key: AccountKey,
    workspaceId: string,
  ): Promise<void> {
    const generation = generations.current.read;
    setSavingWorkspace(true);
    try {
      await clientConnections.selectWorkspace(key, workspaceId);
      if (generation === generations.current.read) await refreshConnections();
    } catch (error) {
      if (generation === generations.current.read) {
        setRead({
          key,
          state: {
            kind: "unavailable",
            reason: connectionErrorKind(error),
            message: connectionError(error),
          },
        });
      }
    } finally {
      if (generation === generations.current.read) setSavingWorkspace(false);
    }
  }

  const server = connections.find(
    (candidate) =>
      candidate.installationAddress === selection?.installationAddress,
  );
  const account = server?.accounts.find(
    (candidate) => candidate.accountId === selection?.accountId,
  );
  const state: WorkspaceState =
    read && selection && sameAccount(read.key, selection)
      ? read.state
      : { kind: "opening" };
  const active: ActiveConnection | null =
    server && account && selection
      ? {
          key: selection,
          serverName: server.name,
          account,
          workspaceId:
            state.kind === "ready"
              ? (state.workspaces.find(
                  (workspace) => workspace.id === account.workspaceId,
                )?.id ??
                state.workspaces[0]?.id ??
                null)
              : null,
          state,
        }
      : null;

  async function completeLogin(key: AccountKey): Promise<void> {
    await refreshConnections();
    if (selectedKey.current && sameAccount(key, selectedKey.current))
      retryWorkspaceRead();
    else select(key);
  }

  async function remove(
    installationAddress: string,
    accountId: string | null,
  ): Promise<void> {
    await clientConnections.remove(installationAddress, accountId);
    if (
      selectedKey.current?.installationAddress === installationAddress &&
      (accountId === null || selectedKey.current.accountId === accountId)
    ) {
      select(null);
    }
    setStatuses((current) => {
      const remaining = new Map(current);
      const server = connections.find(
        (item) => item.installationAddress === installationAddress,
      );
      for (const account of server?.accounts ?? []) {
        if (accountId === null || account.accountId === accountId) {
          remaining.delete(
            accountIdentity({
              installationAddress,
              accountId: account.accountId,
            }),
          );
        }
      }
      return remaining;
    });
    await refreshConnections();
  }

  return {
    connections,
    connectionsError,
    statuses,
    active,
    savingWorkspace,
    select,
    retryWorkspaceRead,
    requireSignIn,
    chooseWorkspace,
    refreshConnections,
    completeLogin,
    remove,
  };
}
