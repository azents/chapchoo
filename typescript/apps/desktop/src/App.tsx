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
import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { DesktopWindowToolbar } from "./DesktopWindowToolbar";
import {
  ConnectionRecovery,
  ServerConnections,
  ServerRail,
} from "./ServerConnections";
import { desktop, desktopError } from "./desktop";
import classes from "./desktop.module.css";
import { useClientContext } from "./useClientContext";
import type { PendingChatSend, UpdateChatSend } from "./AgentChat";
import type { AccountKey } from "./clientConnections";
import type { Agent, CodexSource } from "./desktop";
import type { ReactElement } from "react";

const AgentCreation = lazy(async () => ({
  default: (await import("./AgentCreation")).AgentCreation,
}));
const DesktopChat = lazy(async () => ({
  default: (await import("./AgentChat")).DesktopChat,
}));

const clientModeAvailable = import.meta.env.DEV;

type Selection =
  { kind: "agents" } | { kind: "agent"; id: string } | { kind: "settings" };

type Startup =
  | { kind: "opening" }
  | { kind: "unavailable"; message: string }
  | { kind: "ready"; agents: Agent[] };

interface AppViewProps {
  startup: Startup;
  source: CodexSource;
  selection: Selection;
  selected: Agent | undefined;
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
}

function useAppContainer(): AppViewProps {
  const client = useClientContext(clientModeAvailable);
  const [startup, setStartup] = useState<Startup>({ kind: "opening" });
  const [source, setSource] = useState<CodexSource>("managed");
  const [selection, setSelection] = useState<Selection>({ kind: "agents" });
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [savingSource, setSavingSource] = useState(false);
  const [creating, setCreating] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [pendingSends, setPendingSends] = useState(
    () => new Map<string, PendingChatSend>(),
  );
  const updateSend: UpdateChatSend = useCallback((agentId, update): void => {
    setPendingSends((previous) => {
      const active = previous.get(agentId);
      const next = update(active);
      if (active === next) return previous;
      const pending = new Map(previous);
      if (next) pending.set(agentId, next);
      else pending.delete(agentId);
      return pending;
    });
  }, []);
  const selected =
    selection.kind === "agent"
      ? startup.kind === "ready"
        ? startup.agents.find((agent) => agent.id === selection.id)
        : undefined
      : undefined;

  useEffect(() => {
    let current = true;
    void desktop
      .start()
      .then(async (startup) => {
        const list = await desktop.agents();
        if (current) {
          setSource(startup.codexSource);
          setStartup({ kind: "ready", agents: list });
        }
      })
      .catch((failure: unknown) => {
        if (current)
          setStartup({ kind: "unavailable", message: desktopError(failure) });
      });
    return (): void => {
      current = false;
    };
  }, [attempt]);

  function toggleSidebar(): void {
    setSidebarOpen((open) => !open);
  }

  function select(next: Selection): void {
    setError(null);
    setSelection(next);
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
    setStartup({ kind: "opening" });
    setAttempt((value) => value + 1);
  }
  function openCreation(): void {
    setCreating(true);
  }
  function closeCreation(): void {
    setCreating(false);
  }
  function saveAgent(agent: Agent): void {
    setStartup((current) =>
      current.kind === "ready"
        ? {
            kind: "ready",
            agents: [
              ...current.agents.filter((value) => value.id !== agent.id),
              agent,
            ],
          }
        : current,
    );
    closeCreation();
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
    creating,
    error,
    pendingSend: selected ? pendingSends.get(selected.id) : undefined,
    updateSend,
    toggleSidebar,
    select,
    changeSource,
    observeSource: setSource,
    retryStart,
    openCreation,
    closeCreation,
    saveAgent,
  };
}

function AppView({
  startup,
  source,
  selection,
  selected,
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
}: AppViewProps): ReactElement {
  const agents = startup.kind === "ready" ? startup.agents : null;
  const active = client.active;
  const hasServerRail = client.connections.length > 0;
  const localChat = Boolean(selected && !active);
  const Content = localChat ? "div" : "main";

  function selectConnection(key: AccountKey | null): void {
    client.select(key);
    select({ kind: "agents" });
  }

  async function openConnection(key: AccountKey): Promise<void> {
    await client.completeLogin(key);
    select({ kind: "agents" });
  }

  return (
    <>
      <FontFaces basePath="" />
      <AppMantineProvider defaultColorScheme="auto">
        <div
          className={classes.shell}
          data-sidebar-open={sidebarOpen}
          data-server-rail={hasServerRail}
        >
          <DesktopWindowToolbar
            sidebarOpen={sidebarOpen}
            hasServerRail={hasServerRail}
            toggleSidebar={toggleSidebar}
          />
          {hasServerRail && (
            <div className={classes.serverRail}>
              <ServerRail
                connections={client.connections}
                active={active?.key ?? null}
                onSelect={selectConnection}
              />
            </div>
          )}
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
                {!active &&
                  agents?.map((agent) => (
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
          <Content className={classes.main} data-chat={localChat}>
            {selection.kind === "settings" ? (
              <Stack className={classes.settings}>
                <Title order={1}>Settings</Title>
                {clientModeAvailable && (
                  <ServerConnections
                    connections={client.connections}
                    error={client.connectionsError}
                    statuses={client.statuses}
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
            ) : active ? (
              <Stack align="start" gap="sm">
                <Title order={1}>Workspace</Title>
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
                <Title order={1}>Agents</Title>
                {startup.kind === "unavailable" ? (
                  <>
                    <Alert color="red" role="alert">
                      {startup.message}
                    </Alert>
                    <Button onClick={retryStart}>Try again</Button>
                  </>
                ) : (
                  <Text role="status" c="dimmed">
                    Opening this Mac…
                  </Text>
                )}
              </Stack>
            ) : selected ? (
              <Suspense fallback={<Text role="status">Opening Agent…</Text>}>
                <DesktopChat
                  key={selected.id}
                  agent={selected}
                  source={source}
                  onSource={observeSource}
                  pending={pendingSend}
                  updateSend={updateSend}
                />
              </Suspense>
            ) : (
              <Stack gap="lg">
                <Text size="sm" c="dimmed">
                  This Mac
                </Text>
                <Group justify="space-between" wrap="wrap">
                  <Title order={1}>Agents</Title>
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
                      Connect Codex and give your Agent its own workspace on
                      this Mac.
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
        {creating && (
          <Suspense fallback={null}>
            <AgentCreation onClose={closeCreation} onSaved={saveAgent} />
          </Suspense>
        )}
      </AppMantineProvider>
    </>
  );
}

export const App = createReactContainer("App", useAppContainer, AppView);
