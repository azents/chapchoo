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
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import {
  usePairingLinkContainer,
  type PairingLinkProps,
  type Code,
  type PairedDevicesProps,
} from "./usePairedDevicesContainer";
import type { ReactElement } from "react";
import classes from "./desktop.module.css";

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

function PairingLinkView({
  url,
  copied,
  failed,
  copy,
}: PairingLinkProps): ReactElement {
  return (
    <Stack gap="xs">
      <Button variant="default" onClick={copy}>
        {copied ? "Copied" : "Copy pairing URL"}
      </Button>
      {failed && (
        <TextInput
          label="Pairing URL"
          description="Select and copy the URL manually."
          value={url}
          readOnly
          spellCheck={false}
          onFocus={(event) => event.currentTarget.select()}
        />
      )}
    </Stack>
  );
}

const PairingLink = createReactContainer(
  "PairingLink",
  usePairingLinkContainer,
  PairingLinkView,
);

export function PairedDevicesView({
  view,
  busy,
  failure,
  open,
  relay,
  official,
  available,
  remove,
  setAddress,
  setRemove,
  showPairing,
  pair,
  cancel,
  run,
  read,
  accessValid,
}: PairedDevicesProps): ReactElement {
  const code = view?.invitation;
  const comparison = view?.comparison;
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
          onClick={showPairing}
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
              <Text truncate>
                {name} · {id.slice(0, 8)}
              </Text>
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
                {view.expires && accessValid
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
                On your iPhone, open Add Server → Pair a Mac. Scan this code or
                paste the pairing URL.
              </Text>
              <QR code={code} />
              <PairingLink key={code.id} url={code.url} />
              <Text ta="center" c="dimmed" size="sm">
                Expires at {new Date(code.expires * 1000).toLocaleTimeString()}
              </Text>
              <Group justify="flex-end">
                <Button variant="default" disabled={busy} onClick={cancel}>
                  Cancel
                </Button>
                <Button variant="subtle" disabled={busy} onClick={pair}>
                  New invitation
                </Button>
              </Group>
            </>
          ) : (
            <>
              <Text>This pairing request has ended.</Text>
              <Button onClick={pair} loading={busy}>
                New invitation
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
              {remove[1]} · {remove[0].slice(0, 8)} will lose access to this
              Mac. Pair it again to restore access.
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
