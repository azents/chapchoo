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
  refreshWorkspaces: () => void;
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

function invalidatesWorkspace(reason: string): boolean {
  return [
    "sign_in_required",
    "access_denied",
    "account_removed",
    "session_changed",
  ].includes(reason);
}

export function useClientContext(
  invalidate: (installation: string, accountId?: string) => void,
): ClientContext {
  const [connections, setConnections] = useState<ServerConnection[]>([]);
  const [connectionsError, setConnectionsError] = useState<string | null>(null);
  const [selection, setSelection] = useState<AccountKey | null>(null);
  const [statuses, setStatuses] = useState<Map<string, ConnectionStatus>>(
    () => new Map(),
  );
  const workspaceCache = useRef(
    new Map<string, { workspaces: Workspace[]; checkedAt: number }>(),
  );
  const [read, setRead] = useState<WorkspaceRead | null>(null);
  const [reload, setReload] = useState(0);
  const [savingWorkspace, setSavingWorkspace] = useState(false);
  const generations = useRef({ read: 0, list: 0, selection: 0 });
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
    const lifetime = generations.current;
    void refreshConnections();
    return (): void => {
      ++lifetime.list;
      ++lifetime.selection;
    };
  }, [refreshConnections]);

  useEffect(() => {
    if (!selection) return;
    const lifetime = generations.current;
    const generation = ++lifetime.read;
    const identity = accountIdentity(selection);
    const cached = workspaceCache.current.get(identity);
    let expiry: ReturnType<typeof setTimeout> | undefined;
    void clientConnections.workspaces(selection).then(
      (workspaces) => {
        if (generation === lifetime.read) {
          workspaceCache.current.set(identity, {
            workspaces,
            checkedAt: Date.now(),
          });
          setRead({ key: selection, state: { kind: "ready", workspaces } });
          setStatuses((current) =>
            new Map(current).set(accountIdentity(selection), "available"),
          );
        }
      },
      (error: unknown) => {
        if (generation === lifetime.read) {
          const reason = connectionErrorKind(error);
          const unavailable = (): void => {
            workspaceCache.current.delete(identity);
            setRead({
              key: selection,
              state: {
                kind: "unavailable",
                reason,
                message: connectionError(error),
              },
            });
          };
          if (invalidatesWorkspace(reason)) {
            invalidate(selection.installationAddress, selection.accountId);
          } else if (cached && Date.now() - cached.checkedAt < 5 * 60_000) {
            expiry = setTimeout(
              unavailable,
              cached.checkedAt + 5 * 60_000 - Date.now(),
            );
            return;
          }
          unavailable();
          const status =
            reason === "sign_in_required" ? "sign_in_required" : "unavailable";
          setStatuses((current) =>
            new Map(current).set(accountIdentity(selection), status),
          );
        }
      },
    );
    return (): void => {
      clearTimeout(expiry);
      ++lifetime.read;
    };
  }, [selection, reload, invalidate]);

  useEffect(() => {
    if (!selection) return;
    const refresh = (): void => setReload((value) => value + 1);
    window.addEventListener("online", refresh);
    window.addEventListener("focus", refresh);
    return (): void => {
      window.removeEventListener("online", refresh);
      window.removeEventListener("focus", refresh);
    };
  }, [selection]);

  function select(key: AccountKey | null): void {
    if (key && selectedKey.current && sameAccount(key, selectedKey.current))
      return;
    selectedKey.current = key;
    ++generations.current.read;
    ++generations.current.selection;
    setSavingWorkspace(false);
    const cached = key && workspaceCache.current.get(accountIdentity(key));
    setRead(
      key && cached && Date.now() - cached.checkedAt < 5 * 60_000
        ? { key, state: { kind: "ready", workspaces: cached.workspaces } }
        : null,
    );
    setSelection(key);
  }

  const requireSignIn = useCallback(
    (key: AccountKey): void => {
      workspaceCache.current.delete(accountIdentity(key));
      invalidate(key.installationAddress, key.accountId);
      if (!selectedKey.current || !sameAccount(key, selectedKey.current))
        return;
      ++generations.current.read;
      ++generations.current.selection;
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
    },
    [invalidate],
  );

  const refreshWorkspaces = useCallback(
    () => setReload((count) => count + 1),
    [],
  );
  function retryWorkspaceRead(): void {
    ++generations.current.read;
    ++generations.current.selection;
    setSavingWorkspace(false);
    setRead(null);
    setReload((count) => count + 1);
  }

  async function chooseWorkspace(
    key: AccountKey,
    workspaceId: string,
  ): Promise<void> {
    const generation = ++generations.current.selection;
    setSavingWorkspace(true);
    try {
      await clientConnections.selectWorkspace(key, workspaceId);
      if (generation === generations.current.selection)
        await refreshConnections();
    } catch (error) {
      if (generation === generations.current.selection) {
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
      if (generation === generations.current.selection)
        setSavingWorkspace(false);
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
    workspaceCache.current.delete(accountIdentity(key));
    invalidate(key.installationAddress, key.accountId);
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
    invalidate(installationAddress, accountId ?? undefined);
    for (const key of workspaceCache.current.keys()) {
      const prefix = JSON.stringify([installationAddress]).slice(0, -1);
      if (
        accountId
          ? key === accountIdentity({ installationAddress, accountId })
          : key.startsWith(prefix + ",")
      ) {
        workspaceCache.current.delete(key);
      }
    }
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
    refreshWorkspaces,
    retryWorkspaceRead,
    requireSignIn,
    chooseWorkspace,
    refreshConnections,
    completeLogin,
    remove,
  };
}
