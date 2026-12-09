import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import {
  agentPaletteKeys,
  type AgentPaletteKey,
} from "@chapchoo/web-core/agent-profile";
import { HANDLE_MAX_LENGTH, validHandle } from "@chapchoo/web-core/handle";
import {
  Alert,
  Button,
  Group,
  Modal,
  PasswordInput,
  SegmentedControl,
  Select,
  Stack,
  Text,
  TextInput,
  UnstyledButton,
} from "@mantine/core";
import { useEffect, useRef, useState } from "react";
import { desktop, desktopError } from "./desktop";
import classes from "./desktop.module.css";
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
  operations?: AgentOperations;
  formatError?: (failure: unknown) => string;
  onClose: () => void;
  onSaved: (agent: Agent) => void;
}
interface AgentCreationViewProps {
  name: string;
  handle: string;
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
  operations = desktop,
  formatError = desktopError,
  onClose,
  onSaved,
}: AgentCreationProps): AgentCreationViewProps {
  const [environments, setEnvironments] = useState<Environment[] | null>(null);
  const [environment, setEnvironment] = useState<string | null>(null);
  const mounted = useRef(true);
  const [name, setName] = useState("");
  const [handle, setHandle] = useState("");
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
    void Promise.all([
      operations.connections(),
      operations.profiles(),
      operations.environments?.() ?? null,
    ])
      .then(([available, images, choices]) => {
        if (!current) return;
        setConnections(available);
        setConnection(available[0]?.id ?? null);
        setProfiles(images);
        setProfile(images[0]?.id ?? null);
        setEnvironments(choices);
        setEnvironment(choices?.[0]?.id ?? null);
      })
      .catch((failure: unknown) => {
        if (current) setError(formatError(failure));
      });
    return (): void => {
      current = false;
    };
  }, [operations, formatError]);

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

  const valid =
    name.trim().length > 0 &&
    validHandle(handle) &&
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
        imageAssetKey: profiles.find((choice) => choice.id === profile)
          ?.assetKey,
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
    name,
    handle,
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
  name,
  handle,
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
  return (
    <Modal
      opened
      onClose={close}
      title="New Agent"
      centered
      size="lg"
      closeOnClickOutside={!saving && !connecting}
    >
      <form onSubmit={save}>
        <Stack gap="md">
          {environments && (
            <Select
              label="Execution environment"
              value={environment}
              onChange={setEnvironment}
              data={environments.map((item) => ({
                value: item.id,
                label: item.name,
              }))}
              disabled={environments.length === 0 || saving}
              error={
                environments.length === 0
                  ? "This workspace has no eligible execution environment."
                  : undefined
              }
            />
          )}
          <Group grow align="start">
            <TextInput
              label="Name"
              value={name}
              maxLength={120}
              required
              onChange={(event) => setName(event.currentTarget.value)}
            />
            <TextInput
              label="Handle"
              placeholder="my-agent"
              value={handle}
              error={
                handle !== "" && !validHandle(handle)
                  ? "Use 3–16 lowercase letters or numbers, with hyphens between them."
                  : undefined
              }
              maxLength={HANDLE_MAX_LENGTH}
              required
              onChange={(event) => setHandle(event.currentTarget.value)}
            />
          </Group>
          {profiles.length > 0 && (
            <Group gap="xs" role="group" aria-label="Agent portrait">
              {profiles.map((image) => (
                <UnstyledButton
                  key={image.id}
                  aria-label={image.name}
                  aria-pressed={profile === image.id}
                  className={classes.profileChoice}
                  data-selected={profile === image.id}
                  onClick={() => setProfile(image.id)}
                >
                  <CharacterArtwork
                    assetKey={image.assetKey}
                    className={classes.profileArt}
                  />
                </UnstyledButton>
              ))}
            </Group>
          )}
          <Group gap="xs" role="group" aria-label="Agent color">
            {agentPaletteKeys.map((value) => (
              <UnstyledButton
                key={value}
                aria-label={value}
                aria-pressed={palette === value}
                className={classes.palette}
                data-selected={palette === value}
                style={{
                  background: `var(--chapchoo-profile-${value}-swatch)`,
                }}
                onClick={() => setPalette(value)}
              />
            ))}
          </Group>
          <Select
            label="Codex connection"
            placeholder="Select a model connection"
            value={connection}
            onChange={setConnection}
            data={connections.map((item) => ({
              value: item.id,
              label: item.name,
            }))}
            disabled={adding}
          />
          {adding ? (
            <Stack gap="sm" className={classes.connectionPanel}>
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
                  <Text>Enter this code on the Codex authorization page.</Text>
                  <Text size="xl" fw={650} ff="monospace">
                    {device.state.userCode}
                  </Text>
                  <Button type="button" variant="light" onClick={openDevice}>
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
                  <Button type="button" loading={connecting} onClick={connect}>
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
          ) : (
            <Button
              type="button"
              variant="subtle"
              onClick={() => setAdding(true)}
              style={{ alignSelf: "start" }}
            >
              Add connection
            </Button>
          )}
          {error && (
            <Alert role="alert" color="red">
              {error}
            </Alert>
          )}
          <Group justify="flex-end">
            <Button
              type="button"
              variant="subtle"
              onClick={close}
              disabled={saving || connecting}
            >
              Cancel
            </Button>
            <Button type="submit" disabled={!valid || adding} loading={saving}>
              Create Agent
            </Button>
          </Group>
        </Stack>
      </form>
    </Modal>
  );
}

export const AgentCreation = createReactContainer(
  "AgentCreation",
  useAgentCreationContainer,
  AgentCreationView,
);
