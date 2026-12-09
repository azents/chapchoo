import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import { FontFaces } from "@chapchoo/ui/FontFaces";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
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
import { DesktopWindowToolbar } from "./DesktopWindowToolbar";
import { AgentDetails } from "./AgentDetails";
import {
  ConnectionRecovery,
  LoginDialog,
  ServerConnections,
  ServerRail,
} from "./ServerConnections";
import { remoteAgents } from "./clientAgents";
import type { ModelAttempt } from "./clientAgents";
import { connectionError } from "./clientConnections";
import { desktop, desktopError } from "./desktop";
import classes from "./desktop.module.css";
import { useClientContext } from "./useClientContext";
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

const clientModeAvailable = import.meta.env.DEV;

type Selection =
  | { kind: "agents" }
  | { kind: "agent" | "details"; id: string }
  | { kind: "settings" };

const allAgents: Selection = { kind: "agents" };

type Startup =
  | { kind: "opening" }
  | { kind: "unavailable"; message: string }
  | { kind: "ready"; agents: Agent[] };

interface AppViewProps {
  startup: Startup;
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
  const client = useClientContext(clientModeAvailable);
  const [localStartup, setLocalStartup] = useState<Startup>({
    kind: "opening",
  });
  const [source, setSource] = useState<CodexSource>("managed");
  const [location, setLocation] = useState<{ key: string; value: Selection }>();
  const active = client.active;
  const local = active === null;
  const installationAddress = active?.key.installationAddress;
  const accountId = active?.key.accountId;
  const clientApiUrl = active?.account.clientApiUrl;
  const workspaceId =
    active?.state.kind === "ready" ? active.workspaceId : null;
  const contextKey = active
    ? JSON.stringify([
        installationAddress,
        accountId,
        clientApiUrl,
        workspaceId,
      ])
    : "local";
  const currentScope = useRef<ClientScope | undefined>(undefined);
  const modelAttempts = useRef(new Map<string, ModelAttempt>());
  const requireSignIn = client.requireSignIn;
  const scope = useMemo(() => {
    if (!installationAddress || !accountId || !clientApiUrl || !workspaceId)
      return undefined;
    const account = { installationAddress, accountId };
    const bound: ClientScope = {
      account,
      clientApiUrl,
      workspaceId,
      requireSignIn: (): void => {
        if (currentScope.current === bound) requireSignIn(account);
      },
    };
    return bound;
  }, [
    installationAddress,
    accountId,
    clientApiUrl,
    workspaceId,
    requireSignIn,
  ]);
  currentScope.current = scope;
  const selection = location?.key === contextKey ? location.value : allAgents;
  const agentOperations = useMemo(
    () =>
      scope ? remoteAgents(scope, contextKey, modelAttempts.current) : desktop,
    [contextKey, scope],
  );
  const [remoteStartup, setRemoteStartup] = useState<{
    key: string;
    value: Startup;
  }>();
  const startup = active
    ? remoteStartup?.key === contextKey
      ? remoteStartup.value
      : ({ kind: "opening" } as const)
    : localStartup;
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [savingSource, setSavingSource] = useState(false);
  const [creatingIn, setCreatingIn] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [pendingSends, setPendingSends] = useState(
    () => new Map<string, PendingChatSend>(),
  );
  const updateSend: UpdateChatSend = useCallback(
    (agentId, update): void => {
      const key = JSON.stringify([contextKey, agentId]);
      setPendingSends((previous) => {
        const active = previous.get(key);
        const next = update(active);
        if (active === next) return previous;
        const pending = new Map(previous);
        if (next) pending.set(key, next);
        else pending.delete(key);
        return pending;
      });
    },
    [contextKey],
  );
  const selected =
    selection.kind === "agent" || selection.kind === "details"
      ? startup.kind === "ready"
        ? startup.agents.find((agent) => agent.id === selection.id)
        : undefined
      : undefined;

  const selectedId = selected?.id;
  const selectedHandle = selected?.handle;
  const selectedScope = useMemo(() => {
    if (!scope || !selectedId || !selectedHandle) return undefined;
    return {
      ...scope,
      agentId: selectedId,
      agentHandle: selectedHandle,
    };
  }, [scope, selectedId, selectedHandle]);

  useEffect(() => {
    if (!scope) return;
    let current = true;
    void agentOperations.agents().then(
      (agents) => {
        if (current)
          setRemoteStartup({
            key: contextKey,
            value: { kind: "ready", agents },
          });
      },
      (failure: unknown) => {
        if (current)
          setRemoteStartup({
            key: contextKey,
            value: { kind: "unavailable", message: connectionError(failure) },
          });
      },
    );
    return (): void => {
      current = false;
    };
  }, [agentOperations, attempt, contextKey, scope]);

  useEffect(() => {
    if (!local) return;
    let current = true;
    void Promise.all([desktop.start(), desktop.agents()])
      .then(([startup, list]) => {
        if (current) {
          setSource(startup.codexSource);
          setLocalStartup({ kind: "ready", agents: list });
        }
      })
      .catch((failure: unknown) => {
        if (current)
          setLocalStartup({
            kind: "unavailable",
            message: desktopError(failure),
          });
      });
    return (): void => {
      current = false;
    };
  }, [attempt, local]);

  function toggleSidebar(): void {
    setSidebarOpen((open) => !open);
  }

  function select(next: Selection): void {
    setCreatingIn(null);
    setError(null);
    setLocation({ key: contextKey, value: next });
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
    if (active) setRemoteStartup(undefined);
    else setLocalStartup({ kind: "opening" });
    setAttempt((value) => value + 1);
  }
  function openCreation(): void {
    setCreatingIn(contextKey);
  }
  function closeCreation(): void {
    setCreatingIn(null);
  }
  function saveProfile(agent: Agent): void {
    const withAgent = (current: Startup): Startup =>
      current.kind === "ready"
        ? {
            kind: "ready",
            agents: current.agents.some((value) => value.id === agent.id)
              ? current.agents.map((value) =>
                  value.id === agent.id ? agent : value,
                )
              : [...current.agents, agent],
          }
        : current;
    if (active) {
      setRemoteStartup((current) =>
        current?.key === contextKey
          ? { ...current, value: withAgent(current.value) }
          : current,
      );
    } else setLocalStartup(withAgent);
  }
  function saveAgent(agent: Agent): void {
    saveProfile(agent);
    select({ kind: "agent", id: agent.id });
  }
  return {
    startup,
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
      ? pendingSends.get(JSON.stringify([contextKey, selected.id]))
      : undefined,
    updateSend,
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
  startup,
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

  function selectConnection(key: AccountKey | null): void {
    client.select(key);
    select({ kind: "agents" });
  }

  async function openConnection(key: AccountKey): Promise<void> {
    await client.completeLogin(key);
    select({ kind: "agents" });
  }

  const addServer = (): void => setAddingServer(true);

  return (
    <>
      <FontFaces basePath="" />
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
              onSelect={selectConnection}
              onAdd={clientModeAvailable ? addServer : undefined}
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
                  </UnstyledButton>
                ))}
              </nav>
              <UnstyledButton
                className={classes.navItem}
                data-selected={selection.kind === "settings"}
                aria-current={
                  selection.kind === "settings" ? "page" : undefined
                }
                disabled={agents === null && !clientModeAvailable}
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
              <Suspense fallback={<Text role="status">Opening setup…</Text>}>
                <AgentCreation
                  key={contextKey}
                  onClose={closeCreation}
                  onSaved={saveAgent}
                  operations={agentOperations}
                  formatError={active ? connectionError : desktopError}
                />
              </Suspense>
            ) : selection.kind === "settings" ? (
              <Stack className={classes.settings}>
                {clientModeAvailable && (
                  <ServerConnections
                    connections={client.connections}
                    error={client.connectionsError}
                    statuses={client.statuses}
                    onAdd={addServer}
                    onRefresh={client.refreshConnections}
                    onLogin={openConnection}
                    onOpen={selectConnection}
                    onRemove={client.remove}
                  />
                )}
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
                          void client.chooseWorkspace(active.key, workspaceId);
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
            ) : selected ? (
              <Suspense fallback={<Text role="status">Opening Agent…</Text>}>
                <DesktopChat
                  key={JSON.stringify([contextKey, selected.id])}
                  agent={selected}
                  scope={selectedScope}
                  source={source}
                  onSource={observeSource}
                  pending={pendingSend}
                  updateSend={updateSend}
                  onDetails={() => select({ kind: "details", id: selected.id })}
                />
              </Suspense>
            ) : (
              <Stack gap="lg">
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
                          void client.chooseWorkspace(active.key, workspaceId);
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
    </>
  );
}

export const App = createReactContainer("App", useAppContainer, AppView);
