import {
  Alert,
  Button,
  Group,
  Modal,
  Stack,
  Switch,
  Text,
  TextInput,
  Title,
} from "@mantine/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import type { ReactElement } from "react";
import classes from "./desktop.module.css";

const official = "https://relay.chapchoo.com";
interface Code {
  id: string;
  width: number;
  bits: boolean[];
  expires: number;
}
interface RemoteView {
  address: string;
  configured: boolean;
  enabled: boolean;
  expires: number | null;
  devices: [string, string][];
  invitation: Code | null;
  comparison: [string, string] | null;
}
type Action =
  | { action: "read" | "reconnect" }
  | { action: "pair"; address: string }
  | { action: "allow" | "cancel" | "remove"; id: string }
  | { action: "enable"; enabled: boolean };
function QR({ code }: { code: Code }): ReactElement {
  const side = code.width + 8;
  const path = code.bits
    .map((dark, index) =>
      dark
        ? `M${(index % code.width) + 4} ${Math.floor(index / code.width) + 4}h1v1h-1z`
        : "",
    )
    .join("");
  return (
    <svg
      className={classes.pairCode}
      role="img"
      aria-label="One-time pairing QR code"
      viewBox={`0 0 ${side} ${side}`}
      shapeRendering="crispEdges"
    >
      <rect width={side} height={side} fill="white" />
      <path d={path} fill="black" />
    </svg>
  );
}

export function PairedDevices(): ReactElement {
  const [view, setView] = useState<RemoteView>();
  const [address, setAddress] = useState<string>();
  const [failure, setFailure] = useState(false);
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState(false);
  const [remove, setRemove] = useState<[string, string]>();
  const revision = useRef(0);
  const pending = useRef(false);
  const changed = useRef(false);
  const read = useCallback(async (): Promise<void> => {
    if (pending.current) {
      changed.current = true;
      return;
    }
    const id = ++revision.current;
    try {
      const value = await invoke<RemoteView>("desktop_remote", {
        request: { action: "read" },
      });
      if (id === revision.current) {
        setView(value);
        setFailure(false);
      }
    } catch {
      if (id === revision.current) setFailure(true);
    }
  }, []);
  useEffect(() => {
    let active = true;
    const refresh = (): void => {
      if (active) void read();
    };
    const events = listen("remote-state", refresh);
    void events.then(refresh, refresh);
    window.addEventListener("focus", refresh);
    return (): void => {
      active = false;
      window.removeEventListener("focus", refresh);
      void events.then((stop) => stop()).catch(() => undefined);
    };
  }, [read]);
  async function run(request: Action): Promise<void> {
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    setFailure(false);
    const id = ++revision.current;
    try {
      const next = await invoke<RemoteView>("desktop_remote", { request });
      if (id !== revision.current) return;
      setView(next);
      setAddress(undefined);
      if (request.action === "pair") setOpen(true);
      if (request.action === "allow" || request.action === "cancel")
        setOpen(false);
      if (request.action === "remove") setRemove(undefined);
    } catch {
      if (id === revision.current) setFailure(true);
    } finally {
      pending.current = false;
      setBusy(false);
      if (changed.current) {
        changed.current = false;
        void read();
      }
    }
  }
  const code = view?.invitation;
  const comparison = view?.comparison;
  const relay = address ?? view?.address ?? official;
  const available = relay !== official || view?.configured === true;
  const pair = (): void => {
    void run({ action: "pair", address: relay });
  };
  const cancel = (): void => {
    if (busy) return;
    if (code) void run({ action: "cancel", id: code.id });
    else setOpen(false);
  };
  const error = failure ? (
    <Alert color="red" role="alert">
      Could not update paired devices. Check the relay and try again.
    </Alert>
  ) : null;
  return (
    <Stack className={classes.connectionPanel} gap="md">
      <Group justify="space-between">
        <Title order={3} size="h4">
          Paired devices
        </Title>
        <Button
          size="compact-sm"
          disabled={!view || busy || !available || !relay.trim()}
          onClick={() => {
            if (code) setOpen(true);
            else pair();
          }}
        >
          Pair device
        </Button>
      </Group>
      {view && (
        <>
          {(view.enabled || view.devices.length > 0) && (
            <Switch
              label="Remote access"
              checked={view.enabled}
              disabled={busy}
              onChange={(event) => {
                void run({
                  action: "enable",
                  enabled: event.currentTarget.checked,
                });
              }}
            />
          )}
          {view.devices.map(([id, name]) => (
            <Group key={id} justify="space-between" wrap="nowrap">
              <Text truncate>{name}</Text>
              <Button
                size="compact-sm"
                color="red"
                variant="subtle"
                disabled={busy}
                onClick={() => setRemove([id, name])}
              >
                Remove
              </Button>
            </Group>
          ))}
          {!view.enabled && !code ? (
            <Stack gap="xs">
              <Switch
                label="Use a self-hosted relay"
                checked={relay !== official}
                disabled={busy}
                onChange={(event) =>
                  setAddress(event.currentTarget.checked ? "" : official)
                }
              />
              {relay !== view.address && view.devices.length > 0 && (
                <Text size="sm" c="dimmed">
                  Pairing on another relay moves access for this Mac. Scan a new
                  code on each iPhone to use the new address.
                </Text>
              )}
              {relay !== official && (
                <TextInput
                  label="Relay address"
                  placeholder="https://relay.example.com"
                  type="url"
                  value={relay}
                  onChange={(event) => setAddress(event.currentTarget.value)}
                />
              )}
            </Stack>
          ) : null}
          {!available ? (
            <Text size="sm" c="dimmed">
              The official relay is not configured for this installation.
            </Text>
          ) : relay === official && view.enabled ? (
            <Group justify="space-between">
              <Text size="sm" c="dimmed">
                {view.expires && view.expires * 1000 > Date.now()
                  ? `Relay access valid until ${new Date(view.expires * 1000).toLocaleString()}`
                  : "Waiting for relay access"}
              </Text>
              <Button
                variant="subtle"
                disabled={busy}
                onClick={() => void run({ action: "reconnect" })}
              >
                Reconnect
              </Button>
            </Group>
          ) : null}
        </>
      )}
      {!open && !remove && error}
      {!view && failure && (
        <Button variant="default" onClick={() => void read()}>
          Try again
        </Button>
      )}
      <Modal
        opened={open}
        onClose={cancel}
        title={comparison ? "Allow this iPhone?" : "Pair device"}
        centered
      >
        <Stack>
          {code && comparison ? (
            <>
              <Text ta="center" fw={600}>
                {comparison[0]}
              </Text>
              <Text ta="center" size="sm">
                Check that this code matches the one on your iPhone.
              </Text>
              <Text ta="center" className={classes.pairDigits}>
                {comparison[1]}
              </Text>
              <Text size="sm">
                Allow access to all Agents on this Mac, including future Agents,
                conversations, attachments, sending messages and making work
                decisions.
              </Text>
              <Group justify="flex-end">
                <Button variant="default" disabled={busy} onClick={cancel}>
                  Deny
                </Button>
                <Button
                  loading={busy}
                  onClick={() => void run({ action: "allow", id: code.id })}
                >
                  Allow
                </Button>
              </Group>
            </>
          ) : code ? (
            <>
              <Text ta="center">
                On your iPhone, open Add Server and choose Pair a Mac.
              </Text>
              <QR code={code} />
              <Text ta="center" c="dimmed" size="sm">
                Expires at {new Date(code.expires * 1000).toLocaleTimeString()}
              </Text>
              <Group justify="flex-end">
                <Button variant="default" disabled={busy} onClick={cancel}>
                  Cancel
                </Button>
                <Button variant="subtle" disabled={busy} onClick={pair}>
                  New QR code
                </Button>
              </Group>
            </>
          ) : (
            <>
              <Text>This pairing request has ended.</Text>
              <Button onClick={pair} loading={busy}>
                New QR code
              </Button>
            </>
          )}
          {error}
        </Stack>
      </Modal>
      <Modal
        opened={!!remove}
        onClose={() => {
          if (!busy) setRemove(undefined);
        }}
        title="Remove device?"
        centered
      >
        {remove && (
          <Stack>
            <Text>
              {remove[1]} will lose access to this Mac. Pair it again to restore
              access.
            </Text>
            <Group justify="flex-end">
              <Button
                variant="default"
                disabled={busy}
                onClick={() => setRemove(undefined)}
              >
                Cancel
              </Button>
              <Button
                color="red"
                loading={busy}
                onClick={() => void run({ action: "remove", id: remove[0] })}
              >
                Remove device
              </Button>
            </Group>
            {error}
          </Stack>
        )}
      </Modal>
    </Stack>
  );
}
