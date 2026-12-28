import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import { UnreadBadge } from "@chapchoo/chat/UnreadBadge";
import { notificationCopy } from "@chapchoo/chat/notificationCopy";
import {
  Alert,
  Button,
  Divider,
  Group,
  Menu,
  Modal,
  PasswordInput,
  Stack,
  Text,
  TextInput,
  Title,
  Tooltip,
  UnstyledButton,
} from "@mantine/core";
import { useEffect, useRef, useState } from "react";
import {
  clientConnections,
  connectionError,
  connectionErrorKind,
} from "./clientConnections";
import classes from "./serverConnections.module.css";
import { accountIdentity, sameAccount } from "./useClientContext";
import type {
  AccountKey,
  ConnectionAccount,
  ServerConnection,
  ValidationTicket,
} from "./clientConnections";
import type { TooltipProps } from "@mantine/core";
import type { ActiveConnection, ConnectionStatus } from "./useClientContext";
import type { FormEvent, ReactElement } from "react";

interface LoginTarget {
  address: string;
  account: ConnectionAccount | null;
}

type Management =
  | { kind: "rename"; server: ServerConnection }
  | {
      kind: "remove";
      server: ServerConnection;
      account: ConnectionAccount | null;
    };

interface ServerConnectionsProps {
  connections: ServerConnection[];
  error: string | null;
  statuses: ReadonlyMap<string, ConnectionStatus>;
  onAdd: () => void;
  onRefresh: () => Promise<void>;
  onLogin: (key: AccountKey) => Promise<void>;
  onOpen: (key: AccountKey) => void;
  onRemove: (
    installationAddress: string,
    accountId: string | null,
  ) => Promise<void>;
}

export function LoginDialog({
  target,
  onClose,
  onLogin,
}: {
  target: LoginTarget;
  onClose: () => void;
  onLogin: ServerConnectionsProps["onLogin"];
}): ReactElement {
  const [address, setAddress] = useState(target.address);
  const [email, setEmail] = useState(target.account?.email ?? "");
  const [password, setPassword] = useState("");
  const [ticket, setTicket] = useState<ValidationTicket | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const live = useRef(true);
  const activeTicket = useRef<string | null>(null);

  const cancel = (): void => {
    if (activeTicket.current)
      void clientConnections.cancel(activeTicket.current).catch(() => {});
    activeTicket.current = null;
  };
  useEffect(() => {
    live.current = true;
    return (): void => {
      live.current = false;
      cancel();
    };
  }, []);

  function editAddress(): void {
    cancel();
    setTicket(null);
    setError(null);
    setPassword("");
  }

  async function submit(event: FormEvent<HTMLFormElement>): Promise<void> {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      if (ticket) {
        const enteredPassword = password;
        setPassword("");
        const account = await clientConnections.login(
          ticket.ticketId,
          email,
          enteredPassword,
          target.account?.accountId ?? null,
        );
        if (live.current) {
          await onLogin(account);
          onClose();
        }
      } else {
        const validated = await clientConnections.validate(address);
        if (live.current) {
          activeTicket.current = validated.ticketId;
          setTicket(validated);
        } else {
          void clientConnections.cancel(validated.ticketId).catch(() => {});
        }
      }
    } catch (failure) {
      if (live.current) {
        if (connectionErrorKind(failure) === "validation_expired")
          editAddress();
        setError(connectionError(failure));
      }
    } finally {
      if (live.current) setBusy(false);
    }
  }

  return (
    <Modal
      opened
      onClose={onClose}
      title={
        ticket
          ? "Sign in"
          : target.account
            ? "Sign in again"
            : target.address
              ? "Add account"
              : "Add server"
      }
      closeOnClickOutside={!busy}
      closeOnEscape={!busy}
      withCloseButton={!busy}
      size="sm"
      centered
    >
      <form
        onSubmit={(event) => {
          void submit(event);
        }}
      >
        <Stack gap="md">
          {ticket ? (
            <>
              <Text size="sm" fw={600}>
                {ticket.installationAddress}
              </Text>
              {ticket.clientApiUrl !== ticket.installationAddress && (
                <Text size="sm" c="dimmed">
                  Client API {ticket.clientApiUrl}
                </Text>
              )}
              <TextInput
                label="Email"
                type="email"
                value={email}
                autoComplete="username"
                required
                onChange={(event) => setEmail(event.currentTarget.value)}
                disabled={busy}
              />
              <PasswordInput
                label="Password"
                value={password}
                autoComplete="current-password"
                required
                onChange={(event) => setPassword(event.currentTarget.value)}
                disabled={busy}
              />
            </>
          ) : (
            <TextInput
              label="Server address"
              placeholder="https://chapchoo.example.com"
              value={address}
              onChange={(event) => setAddress(event.currentTarget.value)}
              disabled={busy || Boolean(target.address)}
              required
            />
          )}
          {error && (
            <Alert color="red" role="alert">
              {error}
            </Alert>
          )}
          <Group justify="space-between" wrap="nowrap">
            {ticket && !target.address ? (
              <Button variant="subtle" disabled={busy} onClick={editAddress}>
                Back
              </Button>
            ) : (
              <Button variant="subtle" disabled={busy} onClick={onClose}>
                Cancel
              </Button>
            )}
            <Button type="submit" loading={busy} disabled={!address.trim()}>
              {ticket ? "Sign in" : "Verify server"}
            </Button>
          </Group>
        </Stack>
      </form>
    </Modal>
  );
}

function ManagementDialog({
  action,
  onClose,
  onRemove,
  onRefresh,
}: {
  action: Management;
  onClose: () => void;
  onRemove: ServerConnectionsProps["onRemove"];
  onRefresh: ServerConnectionsProps["onRefresh"];
}): ReactElement {
  const [name, setName] = useState(action.server.name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const rename = action.kind === "rename";
  const removeAccount = action.kind === "remove" ? action.account : null;
  const title = rename
    ? "Rename server"
    : removeAccount
      ? "Disconnect account"
      : "Remove server";

  async function submit(event: FormEvent<HTMLFormElement>): Promise<void> {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      if (rename) {
        await clientConnections.rename(action.server.installationAddress, name);
        await onRefresh();
      } else {
        await onRemove(
          action.server.installationAddress,
          removeAccount?.accountId ?? null,
        );
      }
      onClose();
    } catch (failure) {
      setError(connectionError(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal
      opened
      onClose={onClose}
      title={title}
      centered
      closeOnEscape={!busy}
      closeOnClickOutside={!busy}
      withCloseButton={!busy}
    >
      <form
        onSubmit={(event) => {
          void submit(event);
        }}
      >
        <Stack>
          {rename ? (
            <TextInput
              label="Display name"
              value={name}
              onChange={(event) => setName(event.currentTarget.value)}
              disabled={busy}
              maxLength={100}
              required
            />
          ) : (
            <Text size="sm">
              {removeAccount
                ? `Disconnect ${removeAccount.email} from this Mac?`
                : `Remove ${action.server.name} and its saved sign-ins from this Mac?`}
            </Text>
          )}
          {error && (
            <Alert color="red" role="alert">
              {error}
            </Alert>
          )}
          <Group justify="flex-end">
            <Button variant="subtle" onClick={onClose} disabled={busy}>
              Cancel
            </Button>
            <Button
              type="submit"
              color={rename ? undefined : "red"}
              loading={busy}
              disabled={rename && !name.trim()}
            >
              {rename ? "Save" : removeAccount ? "Disconnect" : "Remove server"}
            </Button>
          </Group>
        </Stack>
      </form>
    </Modal>
  );
}

export function ServerConnections({
  connections,
  statuses,
  error,
  onAdd,
  onRefresh,
  onLogin,
  onOpen,
  onRemove,
}: ServerConnectionsProps): ReactElement {
  const [login, setLogin] = useState<LoginTarget | null>(null);
  const [management, setManagement] = useState<Management | null>(null);

  return (
    <Stack gap="md">
      <Group justify="space-between">
        <Title order={2}>Server connections</Title>
        <Button variant="light" onClick={onAdd}>
          Add server
        </Button>
      </Group>
      {error && (
        <Alert color="red" role="alert">
          <Group justify="space-between">
            <Text size="sm">{error}</Text>
            <Button
              variant="subtle"
              onClick={() => {
                void onRefresh();
              }}
            >
              Retry
            </Button>
          </Group>
        </Alert>
      )}
      {connections.map((server) => (
        <Stack
          key={server.installationAddress}
          className={classes.server}
          gap="xs"
        >
          <Group justify="space-between" wrap="nowrap">
            <Stack gap={2} miw={0}>
              <Text fw={650} truncate>
                {server.name}
              </Text>
              <Text size="sm" c="dimmed" truncate>
                {server.installationAddress}
              </Text>
            </Stack>
            <Menu>
              <Menu.Target>
                <Button variant="subtle" aria-label={`Manage ${server.name}`}>
                  Manage
                </Button>
              </Menu.Target>
              <Menu.Dropdown>
                <Menu.Item
                  onClick={() =>
                    setLogin({
                      address: server.installationAddress,
                      account: null,
                    })
                  }
                >
                  Add account
                </Menu.Item>
                <Menu.Item
                  onClick={() => setManagement({ kind: "rename", server })}
                >
                  Rename server
                </Menu.Item>
                <Menu.Item
                  color="red"
                  onClick={() =>
                    setManagement({ kind: "remove", server, account: null })
                  }
                >
                  Remove server
                </Menu.Item>
              </Menu.Dropdown>
            </Menu>
          </Group>
          {server.accounts.map((account) => {
            const key = {
              installationAddress: server.installationAddress,
              accountId: account.accountId,
            };
            const status = statuses.get(accountIdentity(key));
            return (
              <Group
                key={account.accountId}
                className={classes.account}
                justify="space-between"
                wrap="nowrap"
              >
                <Stack gap={0} miw={0}>
                  <Text size="sm" truncate>
                    {account.email}
                  </Text>
                  <Text size="xs" c="dimmed">
                    {status === "sign_in_required"
                      ? "Sign-in required"
                      : status === "unavailable"
                        ? "Connection unavailable"
                        : status === "available"
                          ? "Available"
                          : "Saved"}
                  </Text>
                </Stack>
                <Group gap="xs" wrap="nowrap">
                  {status === "sign_in_required" && (
                    <Button
                      size="compact-sm"
                      variant="subtle"
                      onClick={() =>
                        setLogin({
                          address: server.installationAddress,
                          account,
                        })
                      }
                    >
                      Sign in again
                    </Button>
                  )}
                  {status === "unavailable" && (
                    <Button
                      size="compact-sm"
                      variant="subtle"
                      onClick={() => onOpen(key)}
                    >
                      Open
                    </Button>
                  )}
                  <Button
                    size="compact-sm"
                    variant="subtle"
                    color="red"
                    onClick={() =>
                      setManagement({ kind: "remove", server, account })
                    }
                  >
                    Disconnect
                  </Button>
                </Group>
              </Group>
            );
          })}
        </Stack>
      ))}
      {login && (
        <LoginDialog
          target={login}
          onClose={() => setLogin(null)}
          onLogin={onLogin}
        />
      )}
      {management && (
        <ManagementDialog
          action={management}
          onClose={() => setManagement(null)}
          onRemove={onRemove}
          onRefresh={onRefresh}
        />
      )}
    </Stack>
  );
}

export function ConnectionRecovery({
  active,
  onRetry,
  onLogin,
  onRemove,
  onRefresh,
}: {
  active: ActiveConnection;
  onRetry: () => void;
  onLogin: ServerConnectionsProps["onLogin"];
  onRemove: ServerConnectionsProps["onRemove"];
  onRefresh: ServerConnectionsProps["onRefresh"];
}): ReactElement | null {
  const [signingIn, setSigningIn] = useState(false);
  const [confirming, setConfirming] = useState(false);
  if (active.state.kind !== "unavailable") return null;
  const server = {
    installationAddress: active.key.installationAddress,
    name: active.serverName,
    accounts: [active.account],
  };
  return (
    <Stack align="start">
      <Alert color="red" role="alert">
        {active.state.message}
      </Alert>
      <Group>
        {active.state.reason === "sign_in_required" ? (
          <Button onClick={() => setSigningIn(true)}>Sign in again</Button>
        ) : (
          <Button onClick={onRetry}>Try again</Button>
        )}
        <Button
          variant="subtle"
          color="red"
          onClick={() => setConfirming(true)}
        >
          Disconnect
        </Button>
      </Group>
      {signingIn && (
        <LoginDialog
          target={{
            address: active.key.installationAddress,
            account: active.account,
          }}
          onClose={() => setSigningIn(false)}
          onLogin={onLogin}
        />
      )}
      {confirming && (
        <ManagementDialog
          action={{ kind: "remove", server, account: active.account }}
          onRemove={onRemove}
          onClose={() => setConfirming(false)}
          onRefresh={onRefresh}
        />
      )}
    </Stack>
  );
}

const railTooltipProps = {
  position: "right",
  offset: 8,
  events: { hover: true, focus: true, touch: false },
  classNames: { tooltip: classes.railTooltip },
} satisfies Pick<TooltipProps, "position" | "offset" | "events" | "classNames">;

export function ServerRail({
  connections,
  active,
  statuses,
  unreadTotals,
  onSelect,
  onAdd,
}: {
  connections: ServerConnection[];
  active: AccountKey | null;
  statuses: ReadonlyMap<string, ConnectionStatus>;
  unreadTotals: ReadonlyMap<string, bigint>;
  onSelect: (key: AccountKey | null) => void;
  onAdd: () => void;
}): ReactElement {
  const locale = navigator.language || "en";
  const localUnread = unreadTotals.get("local") ?? 0n;
  const badge = (count: bigint): ReactElement | null =>
    count > 0n ? (
      <span className={classes.railUnread}>
        <UnreadBadge count={count} locale={locale} />
      </span>
    ) : null;
  return (
    <Tooltip.Group>
      <nav className={classes.rail} aria-label="Server accounts">
        <Tooltip label="This Mac" {...railTooltipProps}>
          <UnstyledButton
            className={classes.railItem}
            aria-label="This Mac"
            aria-description={
              localUnread > 0n
                ? notificationCopy(locale).count(localUnread)
                : undefined
            }
            aria-current={active === null}
            onClick={() => onSelect(null)}
          >
            <span className={classes.railIcon} aria-hidden="true">
              <NavigationIcon name="monitor" />
            </span>
            {badge(localUnread)}
          </UnstyledButton>
        </Tooltip>
        {connections.length > 0 && <Divider className={classes.railDivider} />}
        {connections.flatMap((server) =>
          server.accounts.map((account) => {
            const key = {
              installationAddress: server.installationAddress,
              accountId: account.accountId,
            };
            const label = `${server.name} · ${account.email}`;
            const [accountName] = account.email.split("@", 1);
            const initials =
              (Array.from(server.name)[0] ?? "") +
              (Array.from(accountName ?? "")[0] ?? "");
            const expired =
              statuses.get(accountIdentity(key)) === "sign_in_required";
            const unread = unreadTotals.get(accountIdentity(key)) ?? 0n;
            return (
              <Tooltip
                key={accountIdentity(key)}
                label={expired ? `${label} · Sign-in required` : label}
                {...railTooltipProps}
              >
                <UnstyledButton
                  className={classes.railItem}
                  aria-label={label}
                  aria-description={
                    expired
                      ? "Sign-in required"
                      : unread > 0n
                        ? notificationCopy(locale).count(unread)
                        : undefined
                  }
                  aria-current={Boolean(active && sameAccount(active, key))}
                  onClick={() => onSelect(key)}
                >
                  <span
                    className={classes.railAvatar}
                    aria-hidden="true"
                    data-expired={expired}
                  >
                    {initials.toUpperCase()}
                  </span>
                  {badge(unread)}
                </UnstyledButton>
              </Tooltip>
            );
          }),
        )}
        <Tooltip label="Add server" {...railTooltipProps}>
          <UnstyledButton
            className={classes.railItem}
            aria-label="Add server"
            aria-haspopup="dialog"
            onClick={onAdd}
          >
            <span className={classes.railIcon}>
              <NavigationIcon name="add" />
            </span>
          </UnstyledButton>
        </Tooltip>
      </nav>
    </Tooltip.Group>
  );
}
