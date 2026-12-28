import { useChanges } from "@chapchoo/chat/changes";
import { ConnectionCard } from "@chapchoo/chat/components/ConnectionCard";
import { CodexMark } from "@chapchoo/chat/components/CodexMark";
import connectionClasses from "@chapchoo/chat/components/ConnectionPanel.module.css";
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import {
  AgentEnvironmentChoices,
  AgentSetupHeader,
} from "@chapchoo/chat/components/AgentSetup";
import {
  ProfileImageChoices,
  ProfilePaletteChoices,
} from "@chapchoo/chat/components/ProfileChoices";
import { ProfilePreview } from "@chapchoo/chat/components/ProfilePreview";
import { profileStyle } from "@chapchoo/chat/profilePalette";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import {
  agentPaletteKeys,
  type AgentPaletteKey,
} from "@chapchoo/web-core/agent-profile";
import { HANDLE_MAX_LENGTH, validHandle } from "@chapchoo/web-core/handle";
import {
  Alert,
  Button,
  Group,
  PasswordInput,
  SegmentedControl,
  Stack,
  Text,
  TextInput,
  Title,
} from "@mantine/core";
import { useEffect, useRef, useState } from "react";
import { WorkspaceLocation } from "./Workspace";
import type { AccountKey } from "./clientConnections";
import { desktop, desktopError } from "./desktop";
import classes from "@chapchoo/chat/components/ProfilePresentation.module.css";
import desktopClasses from "./desktop.module.css";
import type {
  Agent,
  AgentOperations,
  Connection,
  DeviceProgress,
  Environment,
  Profile,
} from "./desktop";
import type { FormEvent, ReactElement } from "react";

interface AgentCreationProps {
  account?: AccountKey;
  operations?: AgentOperations;
  formatError?: (failure: unknown) => string;
  onClose: () => void;
  onSaved: (agent: Agent) => void;
}
interface AgentCreationViewProps {
  account?: AccountKey;
  step: 0 | 1 | 2;
  isLocal: boolean;
  advance: () => void;
  previous: () => void;
  name: string;
  handle: string;
  handleStatus: "idle" | "checking" | "available" | "occupied" | "unavailable";
  retryHandle: () => void;
  profile: string | null;
  palette: AgentPaletteKey;
  profiles: Profile[];
  environments: Environment[] | null;
  environment: string | null;
  setEnvironment: (value: string | null) => void;
  connections: Connection[];
  connection: string | null;
  adding: boolean;
  method: string;
  label: string;
  apiKey: string;
  device: DeviceProgress | null;
  saving: boolean;
  connecting: boolean;
  error: string | null;
  valid: boolean;
  setName: (value: string) => void;
  setHandle: (value: string) => void;
  setProfile: (value: string) => void;
  setPalette: (value: AgentPaletteKey) => void;
  setConnection: (value: string | null) => void;
  setAdding: (value: boolean) => void;
  setMethod: (value: string) => void;
  setLabel: (value: string) => void;
  setKey: (value: string) => void;
  save: (event: FormEvent) => void;
  close: () => void;
  connect: () => void;
  cancelConnection: () => void;
  openDevice: () => void;
}

function useAgentCreationContainer({
  account,
  operations = desktop,
  formatError = desktopError,
  onClose,
  onSaved,
}: AgentCreationProps): AgentCreationViewProps {
  const changes = useChanges();
  const [step, setStep] = useState<0 | 1 | 2>(0);
  const [environments, setEnvironments] = useState<Environment[] | null>(null);
  const [environment, setEnvironment] = useState<string | null>(null);
  const mounted = useRef(true);
  const [name, setName] = useState("");
  const [handle, setHandle] = useState("");
  const [handleCheck, setHandleCheck] = useState<{
    candidate: string;
    status: "available" | "occupied" | "unavailable";
  }>();
  const [handleAttempt, setHandleAttempt] = useState(0);
  const [profile, setProfile] = useState<string | null>(null);
  const [palette, setPalette] = useState<AgentPaletteKey>("butter");
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [connections, setConnections] = useState<Connection[]>([]);
  const [connection, setConnection] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [method, setMethod] = useState("chat_gpt");
  const [label, setLabel] = useState("");
  const [key, setKey] = useState("");
  const [device, setDevice] = useState<DeviceProgress | null>(null);
  const [saving, setSaving] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const record = useRef({ value: "", requestId: "" });
  const modelRequest = useRef<
    { method: string; name: string; key: string; id: string } | undefined
  >(undefined);
  const modelBusy = useRef(false);

  useEffect(() => {
    mounted.current = true;
    return (): void => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    let current = true;
    let loading = false;
    let queued = false;
    function load(): void {
      if (loading) {
        queued = true;
        return;
      }
      loading = true;
      void Promise.all([
        operations.connections(),
        operations.profiles(),
        operations.environments?.() ?? null,
      ])
        .then(([available, images, choices]) => {
          if (!current) return;
          setConnections(available);
          setConnection((previous) =>
            available.some((item) => item.id === previous)
              ? previous
              : (available[0]?.id ?? null),
          );
          setProfiles(images);
          setProfile((previous) =>
            images.some((item) => item.id === previous)
              ? previous
              : (images[0]?.id ?? null),
          );
          setEnvironments(choices);
          setEnvironment((previous) =>
            choices?.some((item) => item.id === previous)
              ? previous
              : (choices?.[0]?.id ?? null),
          );
        })
        .catch((failure: unknown) => {
          if (current) setError(formatError(failure));
        })
        .finally(() => {
          loading = false;
          if (current && queued) {
            queued = false;
            load();
          }
        });
    }
    const unsubscribe = changes?.observe((change) => {
      if (["catalog", "ready", "account"].includes(change.scope)) load();
    });
    load();
    return (): void => {
      current = false;
      unsubscribe?.();
    };
  }, [changes, operations, formatError]);

  useEffect(() => {
    if (!device) return;
    const status = device.state.status;
    if (status === "registered") {
      const selected = device.state.authenticationId;
      let current = true;
      void operations
        .connections()
        .then((available) => {
          if (current) {
            setConnections(available);
            setConnection(selected);
            setAdding(false);
            setDevice(null);
          }
        })
        .catch((failure: unknown) => {
          if (current) setError(formatError(failure));
        });
      return (): void => {
        current = false;
      };
    }
    if (
      status !== "pending" &&
      status !== "checking" &&
      status !== "starting" &&
      status !== "exchanging"
    ) {
      return;
    }
    let current = true;
    const delay =
      device.state.status === "pending"
        ? Math.max(250, device.state.nextCheckAt - Date.now())
        : 1000;
    const timer = window.setTimeout(() => {
      void operations
        .pollDevice(device.attemptId)
        .then((next) => {
          if (current) setDevice(next);
        })
        .catch((failure: unknown) => {
          if (current) setError(formatError(failure));
        });
    }, delay);
    return (): void => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [device, operations, formatError]);

  useEffect(() => {
    if (step !== 2 || !validHandle(handle)) return;
    let current = true;
    const timer = window.setTimeout(() => {
      void operations
        .checkHandle(handle)
        .then((available) => {
          if (current)
            setHandleCheck({
              candidate: handle,
              status: available ? "available" : "occupied",
            });
        })
        .catch(() => {
          if (current)
            setHandleCheck({ candidate: handle, status: "unavailable" });
        });
    }, 250);
    return (): void => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [handle, handleAttempt, operations, step]);

  const handleStatus = !validHandle(handle)
    ? "idle"
    : handleCheck?.candidate === handle
      ? handleCheck.status
      : "checking";

  const valid =
    name.trim().length > 0 &&
    handleStatus === "available" &&
    profile !== null &&
    connection !== null &&
    (!operations.environments || environment !== null);

  function connect(): void {
    const secret = method === "openai_api_key" ? key.trim() : "";
    if (
      modelBusy.current ||
      connecting ||
      saving ||
      (method === "openai_api_key" && !secret)
    )
      return;
    modelBusy.current = true;
    setError(null);
    setConnecting(true);
    const name =
      label.trim() || (method === "chat_gpt" ? "ChatGPT" : "OpenAI API key");
    const previous = modelRequest.current;
    const id =
      previous?.method === method &&
      previous.name === name &&
      previous.key === secret
        ? previous.id
        : crypto.randomUUID();
    modelRequest.current = { method, name, key: secret, id };
    const request =
      method === "chat_gpt"
        ? operations.startDevice(id, name).then((value) => {
            if (mounted.current) setDevice(value);
          })
        : operations.registerKey(id, name, secret).then((saved) => {
            if (!mounted.current) return;
            setConnections((previous) => [
              ...previous.filter((value) => value.id !== saved.id),
              saved,
            ]);
            setConnection(saved.id);
            setAdding(false);
            setKey("");
          });
    void request
      .then(
        () => {
          modelRequest.current = undefined;
        },
        (failure: unknown) => {
          if (mounted.current) setError(formatError(failure));
        },
      )
      .finally(() => {
        modelBusy.current = false;
        if (mounted.current) setConnecting(false);
      });
  }

  function cancelConnection(): void {
    modelRequest.current = undefined;
    if (device && device.state.status !== "registered") {
      void operations
        .cancelDevice(device.attemptId, crypto.randomUUID())
        .catch(() => undefined);
    }
    setDevice(null);
    setKey("");
    setAdding(false);
  }

  function save(event: FormEvent): void {
    event.preventDefault();
    if (!valid || !profile || !connection || adding || saving) return;
    setSaving(true);
    setError(null);
    const value = JSON.stringify([
      name.trim(),
      handle,
      profile,
      palette,
      connection,
      environment,
    ]);
    if (record.current.value !== value)
      record.current = { value, requestId: crypto.randomUUID() };
    void operations
      .createAgent({
        requestId: record.current.requestId,
        name: name.trim(),
        handle,
        imageId: profile,
        paletteKey: palette,
        authenticationId: connection,
        ...(environment ? { environmentId: environment } : {}),
      })
      .then((saved) => {
        if (mounted.current) onSaved(saved);
      })
      .catch((failure: unknown) => {
        setError(formatError(failure));
      })
      .finally(() => setSaving(false));
  }

  function close(): void {
    if (saving || connecting) return;
    cancelConnection();
    onClose();
  }

  function openDevice(): void {
    void operations
      .openDevice()
      .catch((failure: unknown) => setError(formatError(failure)));
  }
  return {
    step,
    account,
    isLocal: !operations.environments,
    advance: () => setStep((current) => (current === 0 ? 1 : 2)),
    previous: () => setStep((current) => (current === 2 ? 1 : 0)),
    name,
    handle,
    handleStatus,
    retryHandle: (): void => {
      setHandleCheck(undefined);
      setHandleAttempt((attempt) => attempt + 1);
    },
    profile,
    palette,
    profiles,
    environments,
    environment,
    setEnvironment,
    connections,
    connection,
    adding,
    method,
    label,
    apiKey: key,
    device,
    saving,
    connecting,
    error,
    valid,
    setName,
    setHandle,
    setProfile,
    setPalette,
    setConnection,
    setAdding,
    setMethod,
    setLabel,
    setKey,
    save,
    close,
    connect,
    cancelConnection,
    openDevice,
  };
}

function AgentCreationView({
  account,
  step,
  isLocal,
  advance,
  previous,
  name,
  handle,
  handleStatus,
  retryHandle,
  profile,
  palette,
  profiles,
  environments,
  environment,
  setEnvironment,
  connections,
  connection,
  adding,
  method,
  label,
  apiKey,
  device,
  saving,
  connecting,
  error,
  valid,
  setName,
  setHandle,
  setProfile,
  setPalette,
  setConnection,
  setAdding,
  setMethod,
  setLabel,
  setKey,
  save,
  close,
  connect,
  cancelConnection,
  openDevice,
}: AgentCreationViewProps): ReactElement {
  const locked = saving || connecting;
  const portrait = profiles.find((item) => item.id === profile);
  const previousLabel = step === 0 ? "Cancel" : "Back";
  const continueDisabled =
    step === 0
      ? !isLocal && !environment
      : step === 1
        ? !connection || adding
        : !valid;
  return (
    <AgentTheme palette={palette}>
      <Stack className={classes.creationContent} gap={0} mx="auto" w="100%">
        <AgentSetupHeader
          back={
            <Button
              variant="subtle"
              color="gray"
              size="compact-sm"
              onClick={close}
              disabled={locked}
              leftSection={<NavigationIcon name="back" size="sm" />}
            >
              Agents
            </Button>
          }
          steps={["Environment", "Model connection", "Profile"]}
          step={step}
          title={
            step === 0
              ? "Choose where your Agent runs."
              : step === 1
                ? "Connect a model."
                : "Give your Agent a name."
          }
          hint={
            step === 0
              ? "Choose a computer for your Agent."
              : step === 1
                ? "Choose a connection for Codex."
                : "Choose a profile image and color, too."
          }
        />
        <Stack
          component="form"
          gap="xl"
          style={profileStyle(palette)}
          onSubmit={(event) => {
            event.preventDefault();
            if (continueDisabled || locked) return;
            if (step === 2) save(event);
            else advance();
          }}
        >
          {step === 0 && (
            <Stack gap="lg">
              <AgentEnvironmentChoices
                label="Execution environment"
                items={
                  isLocal
                    ? [
                        {
                          id: "local",
                          name: "Use this Mac",
                          title: "This Mac",
                          kind: "mac",
                        },
                      ]
                    : (environments ?? [])
                }
                selected={isLocal ? "local" : environment}
                disabled={locked}
                onSelect={isLocal ? (): void => undefined : setEnvironment}
              />
              {!isLocal && environments?.length === 0 && (
                <Text c="dimmed">
                  This workspace has no eligible execution environment.
                </Text>
              )}
            </Stack>
          )}
          {step === 1 && (
            <Stack gap="xl" role="group" aria-label="Codex connection">
              {connections.map((item) => {
                const apiKey = item.kind === "openai_api_key";
                const created =
                  item.createdAt === undefined
                    ? undefined
                    : new Date(item.createdAt);
                return (
                  <ConnectionCard
                    key={item.id}
                    basePath=""
                    selected={connection === item.id}
                    name={item.name}
                    codex="Codex"
                    method={
                      item.email ?? (apiKey ? "OpenAI API key" : "ChatGPT")
                    }
                    apiKey={apiKey}
                    badge={apiKey ? "Unverified" : "Registered"}
                    created={
                      created && {
                        label: "Created",
                        text: new Intl.DateTimeFormat(navigator.language, {
                          dateStyle: "medium",
                        }).format(created),
                        dateTime: created.toISOString(),
                      }
                    }
                    choose={{
                      choose: "Choose",
                      selected: "Selected",
                      disabled: adding,
                      onChoose: () => setConnection(item.id),
                    }}
                  />
                );
              })}
              {connections.length === 0 && !adding && (
                <Stack
                  className={connectionClasses.empty}
                  align="center"
                  gap="md"
                >
                  <CodexMark />
                  <Title order={2}>No model connections yet</Title>
                  <Text c="dimmed" ta="center">
                    Connect Codex to continue.
                  </Text>
                  <Button type="button" onClick={() => setAdding(true)}>
                    Connect
                  </Button>
                </Stack>
              )}
              {adding ? (
                <Stack gap="sm" className={desktopClasses.connectionPanel}>
                  <SegmentedControl
                    value={method}
                    onChange={setMethod}
                    disabled={Boolean(device) || connecting}
                    data={[
                      { value: "chat_gpt", label: "ChatGPT" },
                      { value: "openai_api_key", label: "API key" },
                    ]}
                  />
                  {!device && (
                    <TextInput
                      label="Connection name"
                      value={label}
                      onChange={(event) => setLabel(event.currentTarget.value)}
                    />
                  )}
                  {!device && method === "openai_api_key" && (
                    <PasswordInput
                      label="OpenAI API key"
                      value={apiKey}
                      onChange={(event) => setKey(event.currentTarget.value)}
                    />
                  )}
                  {device?.state.status === "pending" && (
                    <>
                      <Text>
                        Enter this code on the Codex authorization page.
                      </Text>
                      <Text size="xl" fw={650} ff="monospace">
                        {device.state.userCode}
                      </Text>
                      <Button
                        type="button"
                        variant="light"
                        onClick={openDevice}
                      >
                        Open ChatGPT
                      </Button>
                    </>
                  )}
                  {device &&
                    ["failed", "expired", "uncertain", "superseded"].includes(
                      device.state.status,
                    ) && (
                      <Alert role="alert" color="red">
                        Connection {device.state.status}. Start a new attempt.
                      </Alert>
                    )}
                  <Group>
                    {(!device ||
                      ["failed", "expired", "uncertain", "superseded"].includes(
                        device.state.status,
                      )) && (
                      <Button
                        type="button"
                        loading={connecting}
                        onClick={connect}
                      >
                        Connect Codex
                      </Button>
                    )}
                    <Button
                      type="button"
                      variant="subtle"
                      disabled={connecting}
                      onClick={cancelConnection}
                    >
                      Cancel connection
                    </Button>
                  </Group>
                </Stack>
              ) : connections.length > 0 ? (
                <Button
                  type="button"
                  variant="subtle"
                  onClick={() => setAdding(true)}
                  style={{ alignSelf: "start" }}
                >
                  Connect
                </Button>
              ) : null}
            </Stack>
          )}
          {step === 2 && (
            <div className={classes.creationGrid}>
              <div className={classes.creationPreview}>
                {portrait && (
                  <ProfilePreview
                    basePath=""
                    assetKey={portrait.assetKey}
                    paletteKey={palette}
                    name={name || "Agent name"}
                    handle={handle}
                    label="Preview"
                  />
                )}
                {validHandle(handle) &&
                  (isLocal ||
                    environments?.find((item) => item.id === environment)
                      ?.kind === "mac") && (
                    <WorkspaceLocation handle={handle} account={account} />
                  )}
              </div>
              <Stack gap="lg">
                <Text size="sm" c="dimmed">
                  {isLocal
                    ? "This Mac"
                    : environments?.find((item) => item.id === environment)
                        ?.name}
                </Text>
                <ProfileImageChoices
                  basePath=""
                  label="Profile image"
                  images={profiles.map((item) => ({
                    ...item,
                    internalName: item.name,
                  }))}
                  selected={profile ?? ""}
                  disabled={locked}
                  onChange={setProfile}
                />
                <TextInput
                  label="Name"
                  value={name}
                  maxLength={120}
                  required
                  disabled={locked}
                  onChange={(event) => setName(event.currentTarget.value)}
                />
                <TextInput
                  label="Handle"
                  placeholder="my-agent"
                  value={handle}
                  description="The handle cannot be changed after creation."
                  inputWrapperOrder={["label", "input", "description", "error"]}
                  autoCapitalize="none"
                  autoCorrect="off"
                  autoComplete="off"
                  spellCheck={false}
                  error={
                    handle && !validHandle(handle)
                      ? "Use 3–16 lowercase letters or numbers, with hyphens between them."
                      : handleStatus === "occupied"
                        ? "That handle is taken."
                        : handleStatus === "unavailable"
                          ? "The handle could not be checked."
                          : undefined
                  }
                  maxLength={HANDLE_MAX_LENGTH}
                  required
                  disabled={locked}
                  onChange={(event) => setHandle(event.currentTarget.value)}
                />
                {(handleStatus === "checking" ||
                  handleStatus === "available") && (
                  <Text size="xs" c="dimmed" aria-live="polite">
                    {handleStatus === "checking"
                      ? "Checking availability…"
                      : "Handle available"}
                  </Text>
                )}
                {handleStatus === "unavailable" && (
                  <Button variant="default" type="button" onClick={retryHandle}>
                    Retry
                  </Button>
                )}
                <ProfilePaletteChoices
                  copy={paletteCopy}
                  selected={palette}
                  disabled={locked}
                  onChange={setPalette}
                  onRandom={() => {
                    const options = agentPaletteKeys.filter(
                      (value) => value !== palette,
                    );
                    const selected =
                      options[Math.floor(Math.random() * options.length)];
                    if (selected) setPalette(selected);
                  }}
                />
              </Stack>
            </div>
          )}
          {error && (
            <Alert role="alert" color="red">
              {error}
            </Alert>
          )}
          <Group
            justify="space-between"
            className={[
              classes.creationFooter,
              step < 2 ? classes.setupFooter : "",
            ].join(" ")}
          >
            <Button
              type="button"
              variant="subtle"
              onClick={step === 0 ? close : previous}
              disabled={locked || adding}
            >
              {previousLabel}
            </Button>
            <Button
              type="submit"
              disabled={continueDisabled}
              loading={saving}
              className={step === 2 ? classes.primary : undefined}
              rightSection={<NavigationIcon name="forward" size="sm" />}
            >
              {step === 2 ? "Create Agent" : "Continue"}
            </Button>
          </Group>
        </Stack>
      </Stack>
    </AgentTheme>
  );
}

export const paletteCopy = {
  palette: "Color",
  randomPalette: "Randomize",
  palettes: {
    butter: "Butter",
    sage: "Sage",
    apricot: "Apricot",
    teal: "Teal",
    lilac: "Lilac",
    rose: "Rose",
  },
};

export const AgentCreation = createReactContainer(
  "AgentCreation",
  useAgentCreationContainer,
  AgentCreationView,
);
