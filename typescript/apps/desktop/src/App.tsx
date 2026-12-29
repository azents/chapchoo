import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import { FontFaces } from "@chapchoo/ui/FontFaces";
import { LoadingFeedback } from "@chapchoo/ui/Feedback";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import { UnreadBadge } from "@chapchoo/chat/UnreadBadge";
import { AppMantineProvider } from "@chapchoo/ui/provider";
import {
  Alert,
  Button,
  Group,
  Radio,
  Select,
  Stack,
  Text,
  Title,
  UnstyledButton,
} from "@mantine/core";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { WorkspaceSettings } from "./Workspace";
import { PairedDevices } from "./PairedDevices";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { nativeNotifications } from "./nativeNotifications";
import type { NativeNotification } from "./nativeNotifications";
import { DesktopWindowToolbar } from "./DesktopWindowToolbar";
import { AgentDetails } from "./AgentDetails";
import {
  ConnectionRecovery,
  LoginDialog,
  ServerConnections,
  ServerRail,
} from "./ServerConnections";
import { ChangesContext, AccountChanges } from "@chapchoo/chat/changes";
import { accountWatch } from "./clientProtocol";
import { remoteAgents } from "./clientAgents";
import type { ModelAttempt } from "./clientAgents";
import { connectionError, connectionErrorKind } from "./clientConnections";
import { desktop, desktopError } from "./desktop";
import classes from "./desktop.module.css";
import {
  DesktopReadCache,
  desktopContextKey,
  refreshAfter,
  retainOnFailure,
} from "./readCache";
import type { RetainedChat } from "./readCache";
import {
  accountIdentity,
  sameAccount,
  useClientContext,
} from "./useClientContext";
import {
  desktopNotifications,
  inactiveAccountUnreadTotal,
  useDesktopNotifications,
  workspaceNotificationStates,
} from "./desktopNotifications";
import type { AgentNotificationState } from "@chapchoo/rpc-client/wire/conversations";
import type { DesktopWorkspaceNotifications } from "./desktopNotifications";
import type { PendingChatSend, UpdateChatSend } from "./AgentChat";
import type { ClientScope } from "./clientProtocol";
import type { AccountKey } from "./clientConnections";
import type { Agent, AgentOperations, CodexSource } from "./desktop";
import type { ReactElement } from "react";

const AgentCreation = lazy(async () => ({
  default: (await import("./AgentCreation")).AgentCreation,
}));
const DesktopChat = lazy(async () => ({
  default: (await import("./AgentChat")).DesktopChat,
}));

type Selection =
  | { kind: "agents" }
  | { kind: "agent" | "details"; id: string }
  | { kind: "settings" };

const allAgents: Selection = { kind: "agents" };
const readLocalNotifications = (): Promise<DesktopWorkspaceNotifications> =>
  workspaceNotificationStates();

type Startup =
  | { kind: "opening" }
  | { kind: "unavailable"; message: string }
  | { kind: "ready"; agents: Agent[]; refreshError?: string };

interface AppViewProps {
  changes: AccountChanges | null;
  startup: Startup;
  notificationStates: ReadonlyMap<string, AgentNotificationState> | undefined;
  unreadTotals: ReadonlyMap<string, bigint>;
  source: CodexSource;
  selection: Selection;
  selected: Agent | undefined;
  contextKey: string;
  agentOperations: AgentOperations;
  selectedScope: ClientScope | undefined;
  client: ReturnType<typeof useClientContext>;
  sidebarOpen: boolean;
  savingSource: boolean;
  creating: boolean;
  error: string | null;
  pendingSend: PendingChatSend | undefined;
  updateSend: UpdateChatSend;
  retained: RetainedChat | undefined;
  notification: NativeNotification | undefined;
  clearNotification: () => void;
  onDenied: () => void;
  toggleSidebar: () => void;
  select: (selection: Selection) => void;
  changeSource: (source: string) => void;
  observeSource: (source: CodexSource) => void;
  retryStart: () => void;
  openCreation: () => void;
  closeCreation: () => void;
  saveAgent: (agent: Agent) => void;
  saveProfile: (agent: Agent) => void;
}

function useAppContainer(): AppViewProps {
  const [cache] = useState(() => new DesktopReadCache());
  const [, updateCache] = useState(0);
  const [pendingSends, setPendingSends] = useState(
    () => new Map<string, { context: string; send: PendingChatSend }>(),
  );
  const rejectedLists = useRef(new Map<string, string>());
  const invalidate = useCallback(
    (installation: string, accountId?: string): void => {
      const prefix = desktopContextKey(installation, accountId);
      cache.clear(prefix);
      for (const key of rejectedLists.current.keys()) {
        if (key === prefix || key.startsWith(prefix.slice(0, -1) + ",")) {
          rejectedLists.current.delete(key);
        }
      }
      setPendingSends(
        (pending) =>
          new Map(
            [...pending].filter(
              ([, entry]) =>
                entry.context !== prefix &&
                !entry.context.startsWith(prefix.slice(0, -1) + ","),
            ),
          ),
      );
      updateCache((value) => value + 1);
    },
    [cache],
  );
  const client = useClientContext(invalidate);
  const [source, setSource] = useState<CodexSource>("managed");
  const [notification, setNotification] = useState<NativeNotification>();
  const clearNotification = useCallback(() => setNotification(undefined), []);
  const [locations, setLocations] = useState(
    () => new Map<string, Selection>(),
  );
  const active = client.active;
  const local = active === null;
  const installationAddress = active?.key.installationAddress;
  const accountId = active?.key.accountId;
  const clientApiUrl = active?.account.clientApiUrl;
  const workspaceId =
    active?.state.kind === "ready" ? active.workspaceId : null;
  const contextKey = installationAddress
    ? desktopContextKey(
        installationAddress,
        accountId,
        clientApiUrl,
        workspaceId ?? undefined,
      )
    : "local";
  const currentScope = useRef<ClientScope | undefined>(undefined);
  const modelAttempts = useRef(new Map<string, ModelAttempt>());
  const requireSignIn = client.requireSignIn;
  const scopeGeneration = cache.generation(contextKey);
  const scope = useMemo(() => {
    if (!installationAddress || !accountId || !clientApiUrl || !workspaceId)
      return undefined;
    const account = { installationAddress, accountId };
    const bound: ClientScope = {
      account,
      clientApiUrl,
      workspaceId,
      requireSignIn: (): void => {
        if (cache.generation(contextKey) === scopeGeneration)
          requireSignIn(account);
      },
    };
    return bound;
  }, [
    installationAddress,
    accountId,
    clientApiUrl,
    workspaceId,
    requireSignIn,
    cache,
    contextKey,
    scopeGeneration,
  ]);
  currentScope.current = scope;
  useEffect(() => {
    const subscription = listen<NativeNotification>(
      "native-notification",
      (event) => setNotification(event.payload),
    );
    return (): void => {
      void subscription.then((stop) => stop()).catch(() => undefined);
    };
  }, []);
  const changes = useMemo(() => (scope ? new AccountChanges() : null), [scope]);
  const refreshWorkspaces = client.refreshWorkspaces;
  useEffect(() => {
    if (!changes || !scope) return;
    const unsubscribe = changes.observe((change) => {
      if (change.scope === "account" || change.scope === "ready")
        refreshWorkspaces();
    });
    const finish = changes.start(accountWatch(scope));
    return (): void => {
      unsubscribe();
      finish();
    };
  }, [changes, scope, refreshWorkspaces]);
  const readWorkspaceNotifications = useCallback(
    () => workspaceNotificationStates(scope),
    [scope],
  );
  const readAccountNotifications = useCallback(
    () => desktopNotifications(scope).read({ limit: 1 }),
    [scope],
  );
  const localNotifications = useDesktopNotifications(
    undefined,
    null,
    true,
    readLocalNotifications,
  );
  const workspaceNotifications = useDesktopNotifications(
    scope,
    changes,
    Boolean(scope),
    readWorkspaceNotifications,
  );
  const accountNotifications = useDesktopNotifications(
    scope,
    changes,
    Boolean(scope),
    readAccountNotifications,
  );
  const [accountTotals, setAccountTotals] = useState(
    () => new Map<string, { api: string; count: bigint }>(),
  );
  const updateAccountTotal = useCallback(
    (key: string, api: string, count?: bigint): void => {
      setAccountTotals((current) => {
        const prior = current.get(key);
        if (count === undefined) {
          if (prior?.api !== api) return current;
          const next = new Map(current);
          next.delete(key);
          return next;
        }
        return prior?.count === count && prior.api === api
          ? current
          : new Map(current).set(key, { api, count });
      });
    },
    [],
  );
  useEffect(() => {
    if (!scope || !accountNotifications.value) return;
    updateAccountTotal(
      accountIdentity(scope.account),
      scope.clientApiUrl,
      accountNotifications.value.unreadTotal,
    );
  }, [scope, accountNotifications.value, updateAccountTotal]);
  const activeNotificationAccount = scope
    ? accountIdentity(scope.account)
    : undefined;
  const notificationAccounts = useMemo(
    () =>
      client.connections
        .flatMap((server) =>
          server.accounts.map(({ accountId, clientApiUrl }) => ({
            account: {
              installationAddress: server.installationAddress,
              accountId,
            },
            clientApiUrl,
          })),
        )
        .filter(
          ({ account }) =>
            client.statuses.get(accountIdentity(account)) !==
            "sign_in_required",
        ),
    [client.connections, client.statuses],
  );
  useEffect(() => {
    void nativeNotifications
      .setAccounts(notificationAccounts)
      .catch(() => undefined);
  }, [notificationAccounts]);
  useEffect(() => {
    const inactive = notificationAccounts.filter(
      ({ account }) => accountIdentity(account) !== activeNotificationAccount,
    );
    if (!inactive.length) return;
    let observing = true;
    const isObserving = (): boolean => observing;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async (): Promise<void> => {
      for (const { account, clientApiUrl } of inactive) {
        if (!isObserving()) return;
        const key = accountIdentity(account);
        try {
          const total = await inactiveAccountUnreadTotal(account, clientApiUrl);
          if (isObserving()) updateAccountTotal(key, clientApiUrl, total);
        } catch (error) {
          const kind = connectionErrorKind(error);
          if (
            isObserving() &&
            (kind === "sign_in_required" ||
              kind === "account_removed" ||
              kind === "access_denied")
          ) {
            updateAccountTotal(key, clientApiUrl);
          }
        }
      }
      if (isObserving()) timer = setTimeout(() => void poll(), 30_000);
    };
    void poll();
    return (): void => {
      observing = false;
      clearTimeout(timer);
    };
  }, [activeNotificationAccount, notificationAccounts, updateAccountTotal]);
  const unreadTotals = useMemo(() => {
    const totals = new Map<string, bigint>([
      ["local", localNotifications.value?.total ?? 0n],
    ]);
    for (const server of client.connections) {
      for (const account of server.accounts) {
        const key = accountIdentity({
          installationAddress: server.installationAddress,
          accountId: account.accountId,
        });
        const cached = accountTotals.get(key);
        if (
          client.statuses.get(key) === "sign_in_required" ||
          (active &&
            key === accountIdentity(active.key) &&
            active.state.kind === "unavailable" &&
            ["access_denied", "account_removed", "session_changed"].includes(
              active.state.reason,
            ))
        )
          continue;
        if (cached?.api === account.clientApiUrl) totals.set(key, cached.count);
      }
    }
    return totals;
  }, [
    accountTotals,
    active,
    client.connections,
    client.statuses,
    localNotifications.value,
  ]);
  const unreadBadgeCount = [...unreadTotals.values()].reduce(
    (sum, count) => sum + count,
    0n,
  );
  useEffect(() => {
    void invoke("desktop_notification_badge", {
      count: String(unreadBadgeCount),
    }).catch(() => undefined);
  }, [unreadBadgeCount]);
  const selection = locations.get(contextKey) ?? allAgents;
  const agentOperations = useMemo((): AgentOperations => {
    const operations = scope
      ? remoteAgents(scope, contextKey, modelAttempts.current)
      : desktop;
    return {
      ...operations,
      profiles: () => cache.readProfiles(contextKey, operations.profiles),
    };
  }, [cache, contextKey, scope]);
  const [listFailures, setListFailures] = useState(
    () => new Map<string, string>(),
  );
  const listFailure = listFailures.get(contextKey);
  const storedAgents = cache.agents.get(contextKey);
  const stale =
    !local &&
    (listFailure !== undefined || !navigator.onLine) &&
    storedAgents &&
    Date.now() - storedAgents.checkedAt >= retainOnFailure;
  const cachedAgents = stale ? undefined : storedAgents;
  const startup: Startup = cachedAgents
    ? {
        kind: "ready",
        agents: cachedAgents.value,
        refreshError: listFailure,
      }
    : listFailure !== undefined
      ? { kind: "unavailable", message: listFailure }
      : rejectedLists.current.has(contextKey)
        ? {
            kind: "unavailable",
            message:
              rejectedLists.current.get(contextKey) ??
              connectionError("access_denied"),
          }
        : { kind: "opening" };
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [savingSource, setSavingSource] = useState(false);
  const [creatingIn, setCreatingIn] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const notificationSelection = useRef<NativeNotification | undefined>(
    undefined,
  );
  useEffect(() => {
    if (!notification || notificationSelection.current === notification) return;
    if (notification.account) {
      if (!active || !sameAccount(active.key, notification.account)) {
        const account = notification.account;
        const saved = client.connections.some(
          (server) =>
            server.installationAddress === account.installationAddress &&
            server.accounts.some(
              (entry) => entry.accountId === account.accountId,
            ),
        );
        if (saved) client.select(account);
        else setNotification(undefined);
        return;
      }
      if (active.state.kind !== "ready") return;
      if (active.workspaceId !== notification.teamId) {
        if (
          active.state.workspaces.some(
            (team) => team.id === notification.teamId,
          )
        ) {
          if (!client.savingWorkspace)
            void client.chooseWorkspace(active.key, notification.teamId);
        } else setNotification(undefined);
        return;
      }
    } else if (active) {
      client.select(null);
      return;
    }
    if (!cachedAgents) return;
    if (cachedAgents.value.some((agent) => agent.id === notification.agentId)) {
      notificationSelection.current = notification;
      setCreatingIn(null);
      setLocations((known) =>
        new Map(known).set(contextKey, {
          kind: "agent",
          id: notification.agentId,
        }),
      );
    } else {
      setNotification(undefined);
    }
  }, [active, cachedAgents, client, contextKey, notification]);
  const selected =
    selection.kind === "agent" || selection.kind === "details"
      ? startup.kind === "ready"
        ? startup.agents.find((agent) => agent.id === selection.id)
        : undefined
      : undefined;

  const selectedId = selected?.id;
  const actualAgent = useRef<string | undefined>(undefined);
  actualAgent.current = selectedId;
  const chatGeneration = selectedId
    ? cache.chatGeneration(contextKey, selectedId)
    : 0;
  const updateSend: UpdateChatSend = useCallback(
    (agentId, update): void => {
      const key = JSON.stringify([contextKey, agentId]);
      setPendingSends((previous) => {
        if (
          agentId !== selectedId ||
          chatGeneration !== cache.chatGeneration(contextKey, agentId)
        )
          return previous;
        const active = previous.get(key)?.send;
        const next = update(active);
        if (active === next) return previous;
        const pending = new Map(previous);
        if (next) pending.set(key, { context: contextKey, send: next });
        else pending.delete(key);
        return pending;
      });
    },
    [cache, contextKey, chatGeneration, selectedId],
  );
  const selectedHandle = selected?.handle;
  const selectedScope = useMemo(() => {
    if (!scope || !selectedId || !selectedHandle) return undefined;
    return {
      ...scope,
      agentId: selectedId,
      agentHandle: selectedHandle,
    };
  }, [scope, selectedId, selectedHandle]);

  const listReads = useRef(new Map<string, Promise<Agent[]>>());
  const retryRequested = useRef<string | undefined>(undefined);

  useEffect(() => {
    if (!scope && !local) return;
    let current = true;
    let expiry: ReturnType<typeof setTimeout> | undefined;
    const load = (): void => {
      clearTimeout(expiry);
      if (rejectedLists.current.has(contextKey)) return;
      const prior = cache.agents.get(contextKey);
      const generation = cache.generation(contextKey);
      const forced = retryRequested.current === contextKey;
      if (!forced && prior && Date.now() - prior.checkedAt < refreshAfter)
        return;
      retryRequested.current = undefined;
      let pending = listReads.current.get(contextKey);
      if (!pending) {
        const request = agentOperations.agents().finally(() => {
          if (listReads.current.get(contextKey) === request)
            listReads.current.delete(contextKey);
        });
        listReads.current.set(contextKey, request);
        pending = request;
      }
      void pending
        .then((agents) => {
          if (!current || generation !== cache.generation(contextKey)) return;
          // A save may have completed after this read started.
          if (cache.agents.get(contextKey) === prior)
            cache.agents.set(contextKey, {
              value: agents,
              checkedAt: Date.now(),
            });
          setListFailures((failures) => {
            if (!failures.has(contextKey)) return failures;
            const next = new Map(failures);
            next.delete(contextKey);
            return next;
          });
          updateCache((value) => value + 1);
        })
        .catch((failure: unknown) => {
          if (!current || generation !== cache.generation(contextKey)) return;
          const kind = connectionErrorKind(failure);
          const stale = cache.agents.get(contextKey);
          const remaining = stale
            ? stale.checkedAt + retainOnFailure - Date.now()
            : 0;
          setListFailures((failures) =>
            new Map(failures).set(
              contextKey,
              scope ? connectionError(failure) : desktopError(failure),
            ),
          );
          if (
            scope &&
            [
              "access_denied",
              "sign_in_required",
              "account_removed",
              "session_changed",
            ].includes(kind)
          ) {
            rejectedLists.current.set(contextKey, connectionError(failure));
            cache.clear(contextKey);
            updateCache((value) => value + 1);
          } else if (remaining > 0) {
            expiry = setTimeout(() => {
              if (cache.agents.get(contextKey) === stale)
                cache.agents.delete(contextKey);
              updateCache((value) => value + 1);
            }, remaining);
          } else {
            cache.agents.delete(contextKey);
            updateCache((value) => value + 1);
          }
        });
    };
    load();
    window.addEventListener("focus", load);
    window.addEventListener("online", load);
    const reads = listReads.current;
    let dirty = false;
    const reload = (): void => {
      if (!current || dirty) return;
      const pending = reads.get(contextKey);
      if (pending) {
        dirty = true;
        const after = (): void => {
          dirty = false;
          reload();
        };
        void pending.then(after, after);
        return;
      }
      retryRequested.current = contextKey;
      load();
    };
    const paired = local ? listen("local-agent-change", reload) : undefined;
    const unsubscribe = changes?.observe((change) => {
      if (change.scope !== "chat") reload();
    });
    return (): void => {
      current = false;
      unsubscribe?.();
      void paired?.then((stop) => stop()).catch(() => undefined);
      reads.delete(contextKey);
      clearTimeout(expiry);
      window.removeEventListener("focus", load);
      window.removeEventListener("online", load);
    };
  }, [agentOperations, attempt, cache, contextKey, local, scope, changes]);

  useEffect(() => {
    if (!local) return;
    let current = true;
    void desktop
      .start()
      .then(({ codexSource }) => {
        if (current) setSource(codexSource);
      })
      .catch(() => {});
    return (): void => {
      current = false;
    };
  }, [attempt, local]);

  const retained = useMemo(
    () => (selectedId ? cache.chat(contextKey, selectedId) : undefined),
    [cache, selectedId, contextKey],
  );
  const onDenied = useCallback((): void => {
    if (scopeGeneration !== cache.generation(contextKey) || !selectedId) return;
    cache.clear(contextKey, selectedId);
    setPendingSends((previous) => {
      const pending = new Map(previous);
      pending.delete(JSON.stringify([contextKey, selectedId]));
      return pending;
    });
    if (currentScope.current === scope && actualAgent.current === selectedId) {
      setLocations((known) => new Map(known).set(contextKey, allAgents));
      retryRequested.current = contextKey;
      setAttempt((value) => value + 1);
    }
  }, [cache, contextKey, scope, scopeGeneration, selectedId]);

  function toggleSidebar(): void {
    setSidebarOpen((open) => !open);
  }

  function select(next: Selection): void {
    setCreatingIn(null);
    setError(null);
    setLocations((known) => new Map(known).set(contextKey, next));
  }

  function changeSource(next: string): void {
    if (savingSource || (next !== "managed" && next !== "local")) return;
    setError(null);
    setSavingSource(true);
    void desktop
      .codexSource(next)
      .then(() => setSource(next))
      .catch((failure: unknown) => {
        setError(desktopError(failure));
      })
      .finally(() => setSavingSource(false));
  }

  function retryStart(): void {
    rejectedLists.current.delete(contextKey);
    retryRequested.current = contextKey;
    setListFailures((failures) => {
      const next = new Map(failures);
      next.delete(contextKey);
      return next;
    });
    setAttempt((value) => value + 1);
  }
  function openCreation(): void {
    setCreatingIn(contextKey);
  }
  function closeCreation(): void {
    setCreatingIn(null);
  }
  function saveProfile(agent: Agent): void {
    const current = cache.agents.get(contextKey);
    if (!current) return;
    const found = current.value.some((item) => item.id === agent.id);
    cache.agents.set(contextKey, {
      value: found
        ? current.value.map((item) => (item.id === agent.id ? agent : item))
        : [...current.value, agent],
      checkedAt: current.checkedAt,
    });
    updateCache((value) => value + 1);
  }
  function saveAgent(agent: Agent): void {
    saveProfile(agent);
    select({ kind: "agent", id: agent.id });
  }
  return {
    changes,
    startup,
    notificationStates: (local ? localNotifications : workspaceNotifications)
      .value?.states,
    unreadTotals,
    source,
    selection,
    selected,
    client,
    sidebarOpen,
    savingSource,
    creating: creatingIn === contextKey,
    error,
    contextKey,
    agentOperations,
    selectedScope,
    pendingSend: selected
      ? pendingSends.get(JSON.stringify([contextKey, selected.id]))?.send
      : undefined,
    updateSend,
    retained,
    notification,
    clearNotification,
    onDenied,
    toggleSidebar,
    select,
    changeSource,
    observeSource: setSource,
    retryStart,
    openCreation,
    closeCreation,
    saveAgent,
    saveProfile,
  };
}

function AppView({
  changes,
  startup,
  notificationStates,
  unreadTotals,
  source,
  selection,
  selected,
  contextKey,
  agentOperations,
  selectedScope,
  client,
  sidebarOpen,
  savingSource,
  creating,
  error,
  pendingSend,
  updateSend,
  retained,
  notification,
  clearNotification,
  onDenied,
  toggleSidebar,
  select,
  changeSource,
  observeSource,
  retryStart,
  openCreation,
  closeCreation,
  saveAgent,
  saveProfile,
}: AppViewProps): ReactElement {
  const agents = startup.kind === "ready" ? startup.agents : null;
  const [addingServer, setAddingServer] = useState(false);
  const active = client.active;
  const chatOpen =
    selected !== undefined && selection.kind === "agent" && !creating;
  const Content = chatOpen ? "div" : "main";
  const choosingWorkspace = Boolean(active && !active.workspaceId);
  const title = creating
    ? "New Agent"
    : selection.kind === "settings"
      ? "Settings"
      : (selected?.name ?? (choosingWorkspace ? "Workspace" : "Agents"));

  function leaveConnection(): void {
    if (selection.kind === "settings") select({ kind: "agents" });
    else closeCreation();
  }

  function selectConnection(key: AccountKey | null): void {
    if (!key && !active) return;
    if (key && active && sameAccount(key, active.key)) return;
    leaveConnection();
    client.select(key);
  }

  async function openConnection(key: AccountKey): Promise<void> {
    await client.completeLogin(key);
    leaveConnection();
  }

  const addServer = (): void => setAddingServer(true);

  return (
    <>
      <FontFaces basePath="" />
      <ChangesContext.Provider value={changes}>
        <AppMantineProvider defaultColorScheme="auto">
          <div className={classes.shell} data-sidebar-open={sidebarOpen}>
            <DesktopWindowToolbar
              sidebarOpen={sidebarOpen}
              title={title}
              toggleSidebar={toggleSidebar}
            />
            <div className={classes.serverRail}>
              <ServerRail
                connections={client.connections}
                active={active?.key ?? null}
                statuses={client.statuses}
                unreadTotals={unreadTotals}
                onSelect={selectConnection}
                onAdd={addServer}
              />
            </div>
            <aside
              id="desktop-sidebar"
              className={classes.sidebar}
              inert={!sidebarOpen}
              aria-hidden={!sidebarOpen}
            >
              <div className={classes.sidebarContents}>
                <Group gap={8} className={classes.workspace}>
                  <NavigationIcon name="personal" />
                  <Stack miw={0} gap={0}>
                    <Text fw={650} truncate>
                      {active?.serverName ?? "This Mac"}
                    </Text>
                    {active && (
                      <Text size="xs" c="dimmed" truncate>
                        {active.account.email}
                      </Text>
                    )}
                  </Stack>
                </Group>
                <nav
                  aria-label={
                    active
                      ? "Agents on " + active.serverName
                      : "Agents on this Mac"
                  }
                  className={classes.navigation}
                >
                  <UnstyledButton
                    className={classes.navItem}
                    data-selected={selection.kind === "agents"}
                    aria-current={
                      selection.kind === "agents" ? "page" : undefined
                    }
                    onClick={() => select({ kind: "agents" })}
                  >
                    <NavigationIcon name="agents" /> All Agents
                  </UnstyledButton>
                  {agents?.map((agent) => (
                    <UnstyledButton
                      key={agent.id}
                      className={classes.navItem}
                      data-selected={selected?.id === agent.id}
                      aria-current={
                        selected?.id === agent.id ? "page" : undefined
                      }
                      onClick={() => select({ kind: "agent", id: agent.id })}
                    >
                      <CharacterArtwork
                        assetKey={agent.imageAssetKey}
                        className={classes.thumbnail}
                      />
                      <span className={classes.clip}>{agent.name}</span>
                      <UnreadBadge
                        count={
                          notificationStates?.get(agent.id)?.unreadCount ?? 0n
                        }
                        muted={notificationStates?.get(agent.id)?.muted}
                        locale={navigator.language || "en"}
                      />
                    </UnstyledButton>
                  ))}
                </nav>
                <UnstyledButton
                  className={classes.navItem}
                  data-selected={selection.kind === "settings"}
                  aria-current={
                    selection.kind === "settings" ? "page" : undefined
                  }
                  onClick={() => select({ kind: "settings" })}
                >
                  <NavigationIcon name="settings" /> Settings
                </UnstyledButton>
              </div>
            </aside>
            <Content
              aria-labelledby={chatOpen ? undefined : "desktop-window-title"}
              className={classes.main}
              data-chat={chatOpen}
            >
              {creating ? (
                <Suspense
                  fallback={<LoadingFeedback message="Opening setup…" />}
                >
                  <AgentCreation
                    key={contextKey}
                    account={active?.key}
                    onClose={closeCreation}
                    onSaved={saveAgent}
                    operations={agentOperations}
                    formatError={active ? connectionError : desktopError}
                  />
                </Suspense>
              ) : selection.kind === "settings" ? (
                <Stack className={classes.settings}>
                  {!active && <PairedDevices />}
                  {!active && <WorkspaceSettings />}
                  <ServerConnections
                    connections={client.connections}
                    error={client.connectionsError}
                    statuses={client.statuses}
                    onAdd={addServer}
                    onRefresh={client.refreshConnections}
                    onLogin={openConnection}
                    onOpen={(key) => {
                      if (active && sameAccount(active.key, key))
                        select({ kind: "agents" });
                      else selectConnection(key);
                    }}
                    onRemove={client.remove}
                  />
                  {!active && agents !== null && (
                    <Radio.Group
                      label="Codex runtime"
                      value={source}
                      onChange={changeSource}
                    >
                      <Stack gap="sm" mt="sm">
                        <Radio
                          value="managed"
                          label="Chapchoo-managed Codex"
                          disabled={savingSource}
                          description="Downloads the supported release when an Agent first runs."
                        />
                        <Radio
                          value="local"
                          label="Local Codex"
                          disabled={savingSource}
                          description="Uses a compatible Codex CLI installed on this Mac."
                        />
                      </Stack>
                    </Radio.Group>
                  )}
                  {error && (
                    <Alert color="red" role="alert">
                      {error}
                    </Alert>
                  )}
                </Stack>
              ) : active && !active.workspaceId ? (
                <Stack align="start" gap="sm">
                  {active.state.kind === "ready" &&
                    active.state.workspaces.length > 0 && (
                      <Select
                        label="Workspace"
                        data={active.state.workspaces.map((workspace) => ({
                          value: workspace.id,
                          label: workspace.name,
                        }))}
                        value={active.workspaceId}
                        allowDeselect={false}
                        disabled={client.savingWorkspace}
                        onChange={(workspaceId) => {
                          if (workspaceId)
                            void client.chooseWorkspace(
                              active.key,
                              workspaceId,
                            );
                        }}
                      />
                    )}
                  {active.state.kind === "ready" &&
                    active.state.workspaces.length === 0 && (
                      <Text size="sm" c="dimmed">
                        No workspaces are available.
                      </Text>
                    )}
                  {active.state.kind === "opening" && (
                    <Text role="status" c="dimmed">
                      Opening workspace…
                    </Text>
                  )}
                  <ConnectionRecovery
                    key={JSON.stringify(active.key)}
                    active={active}
                    onRetry={client.retryWorkspaceRead}
                    onLogin={openConnection}
                    onRemove={client.remove}
                    onRefresh={client.refreshConnections}
                  />
                </Stack>
              ) : agents === null ? (
                <Stack align="start" gap="sm">
                  {startup.kind === "unavailable" ? (
                    <>
                      <Alert color="red" role="alert">
                        {startup.message}
                      </Alert>
                      <Button onClick={retryStart}>Try again</Button>
                    </>
                  ) : (
                    <Text role="status" c="dimmed">
                      {active ? "Opening Agents…" : "Opening this Mac…"}
                    </Text>
                  )}
                </Stack>
              ) : selected && selection.kind === "details" ? (
                <AgentDetails
                  key={JSON.stringify([contextKey, selected.id])}
                  agent={selected}
                  operations={agentOperations}
                  scope={selectedScope}
                  formatError={active ? connectionError : desktopError}
                  onOpenChat={() => select({ kind: "agent", id: selected.id })}
                  onSaved={saveProfile}
                />
              ) : selected && retained ? (
                <Suspense
                  fallback={<LoadingFeedback message="Opening Agent…" />}
                >
                  <DesktopChat
                    key={JSON.stringify([contextKey, selected.id])}
                    agent={selected}
                    scope={selectedScope}
                    source={source}
                    onSource={observeSource}
                    pending={pendingSend}
                    updateSend={updateSend}
                    retained={retained}
                    notification={
                      notification?.agentId === selected.id
                        ? notification
                        : undefined
                    }
                    clearNotification={clearNotification}
                    onDenied={onDenied}
                    onDetails={() =>
                      select({ kind: "details", id: selected.id })
                    }
                  />
                </Suspense>
              ) : (
                <Stack gap="lg">
                  {startup.kind === "ready" && startup.refreshError ? (
                    <Group gap="xs">
                      <Text size="sm" c="dimmed" role="status">
                        {startup.refreshError}
                      </Text>
                      <Button size="xs" variant="subtle" onClick={retryStart}>
                        Try again
                      </Button>
                    </Group>
                  ) : null}
                  {active?.state.kind === "ready" &&
                    active.state.workspaces.length > 1 && (
                      <Select
                        label="Workspace"
                        data={active.state.workspaces.map(({ id, name }) => ({
                          value: id,
                          label: name,
                        }))}
                        value={active.workspaceId}
                        allowDeselect={false}
                        disabled={client.savingWorkspace}
                        onChange={(workspaceId) => {
                          if (workspaceId)
                            void client.chooseWorkspace(
                              active.key,
                              workspaceId,
                            );
                        }}
                      />
                    )}
                  <Group justify="end">
                    <Button
                      leftSection={<NavigationIcon name="add" size="sm" />}
                      onClick={openCreation}
                    >
                      New Agent
                    </Button>
                  </Group>
                  {agents.length === 0 ? (
                    <Stack align="start" className={classes.empty} gap="xs">
                      <Title order={2}>Create your first Agent</Title>
                      <Text c="dimmed">
                        {active
                          ? "Connect Codex and choose an available workspace computer."
                          : "Connect Codex and give your Agent its own workspace on this Mac."}
                      </Text>
                    </Stack>
                  ) : (
                    <div className={classes.grid}>
                      {agents.map((agent) => (
                        <AgentTheme key={agent.id} palette={agent.paletteKey}>
                          <UnstyledButton
                            className={classes.card}
                            onClick={() =>
                              select({ kind: "agent", id: agent.id })
                            }
                          >
                            <CharacterArtwork
                              assetKey={agent.imageAssetKey}
                              className={classes.cardArt}
                            />
                            <Stack gap={4} miw={0}>
                              <Text fw={650} size="lg" className={classes.clip}>
                                {agent.name}
                              </Text>
                              <Text size="sm" className={classes.clip}>
                                @{agent.handle}
                              </Text>
                              <Group gap={6} mt={4}>
                                <Text size="sm">Open</Text>
                                <NavigationIcon name="forward" size="sm" />
                              </Group>
                            </Stack>
                          </UnstyledButton>
                        </AgentTheme>
                      ))}
                    </div>
                  )}
                </Stack>
              )}
            </Content>
          </div>
          {addingServer && (
            <LoginDialog
              target={{ address: "", account: null }}
              onClose={() => setAddingServer(false)}
              onLogin={openConnection}
            />
          )}
        </AppMantineProvider>
      </ChangesContext.Provider>
    </>
  );
}

export const App = createReactContainer("App", useAppContainer, AppView);
