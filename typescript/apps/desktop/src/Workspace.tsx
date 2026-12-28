import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import {
  Alert,
  Button,
  Group,
  Modal,
  Stack,
  Text,
  Title,
  Loader,
} from "@mantine/core";
import { invoke } from "@tauri-apps/api/core";
import { useState, useEffect } from "react";
import type { ReactElement } from "react";
import type { AccountKey } from "./clientConnections";
import classes from "./desktop.module.css";

interface Item {
  id: string;
  name: string;
  owner: string;
  path: string;
}
interface Inventory {
  root: string;
  items: Item[];
  retained: [string, number][];
  available: boolean;
  at_default: boolean;
  initialized: boolean;
  interrupted: boolean;
  busy: boolean;
}
interface Proposal {
  id: string;
  destination: string;
  bytes: number;
  count: number;
}
function failureText(e: unknown): string {
  return typeof e === "string" ? e : "Reconnect the drive and try again.";
}
function size(bytes: number): string {
  const unit = bytes >= 1048576 ? "MB" : bytes >= 1024 ? "KB" : "B";
  return (
    new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 }).format(
      bytes / (unit === "MB" ? 1048576 : unit === "KB" ? 1024 : 1),
    ) +
    " " +
    unit
  );
}
function PathLabel({ path }: { path: string }): ReactElement {
  return (
    <Text size="sm" c="dimmed" className={classes.workspacePath}>
      {path}
    </Text>
  );
}

interface SettingsProps {
  listing?: Inventory;
  proposal?: Proposal;
  failure?: string;
  busy: boolean;
  open: (id?: string) => void;
  review: (restore: boolean) => void;
  cancel: () => void;
  retry: () => void;
  locate: () => void;
  confirm: () => void;
}
function useWorkspaceContainer(): SettingsProps {
  const [listing, setListing] = useState<Inventory>();
  const [proposal, setProposal] = useState<Proposal>();
  const [failure, setFailure] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [version, setVersion] = useState(0);
  function refresh(): void {
    setVersion((v) => v + 1);
  }
  useEffect(() => {
    let current = true;
    let timeout: number | undefined;
    void invoke<Inventory>("workspace_list")
      .then((view) => {
        if (current) {
          setListing(view);
          if (view.busy) timeout = window.setTimeout(refresh, 1000);
        }
      })
      .catch((e: unknown) => {
        if (current) setFailure(failureText(e));
      });
    return (): void => {
      current = false;
      window.clearTimeout(timeout);
    };
  }, [version]);
  function run(operation: () => Promise<void>): void {
    setFailure(undefined);
    setBusy(true);
    void operation()
      .catch((e: unknown) => setFailure(failureText(e)))
      .finally(() => {
        setBusy(false);
        refresh();
      });
  }
  return {
    listing,
    proposal,
    failure,
    busy: busy || Boolean(listing?.busy),
    open: (id?: string): void => run(() => invoke("workspace_reveal", { id })),
    review: (restore: boolean): void =>
      run(async () => {
        const r = await invoke<Proposal | null>("workspace_review", {
          restore,
        });
        setProposal(r ?? undefined);
      }),
    cancel: (): void => setProposal(undefined),
    locate: (): void => run(() => invoke("workspace_locate")),
    retry: (): void => run(() => invoke("workspace_recover")),
    confirm: (): void => {
      if (!proposal) return;
      setProposal(undefined);
      run(() => invoke("workspace_confirm", { id: proposal.id }));
    },
  };
}
function WorkspaceView({
  listing,
  proposal,
  failure,
  busy,
  open,
  review,
  cancel,
  retry,
  locate,
  confirm,
}: ReturnType<typeof useWorkspaceContainer>): ReactElement {
  const disabled = busy || !listing || listing.interrupted;
  return (
    <Stack className={classes.connectionPanel} gap="md">
      <Group justify="space-between">
        <Title order={3} size="h4">
          Agent workspaces
        </Title>
        {listing && (
          <Text c="dimmed" size="sm">
            {listing.items.length}{" "}
            {listing.items.length === 1 ? "Agent" : "Agents"}
          </Text>
        )}
      </Group>
      {listing && (
        <>
          <Stack gap="xs">
            <PathLabel path={listing.root} />
            <Group gap="xs">
              <Button
                variant="default"
                size="compact-sm"
                disabled={disabled || !listing.available}
                onClick={() => open()}
              >
                Open in Finder
              </Button>
              <Button
                variant="default"
                size="compact-sm"
                disabled={disabled}
                onClick={() => review(false)}
              >
                Change location…
              </Button>
              <Button
                variant="subtle"
                size="compact-sm"
                disabled={disabled || listing.at_default}
                onClick={() => review(true)}
              >
                Restore default…
              </Button>
            </Group>
          </Stack>
          {listing.items.map((item) => (
            <Stack key={item.id} gap="xs">
              <Group justify="space-between">
                <Text fw={600} size="sm">
                  {item.name}
                </Text>
                <Button
                  size="compact-sm"
                  variant="subtle"
                  disabled={disabled || !listing.available}
                  onClick={() => open(item.id)}
                >
                  Open in Finder
                </Button>
              </Group>
              <Text size="xs" className={classes.workspacePath}>
                {item.owner}
              </Text>
              <PathLabel path={item.path} />
            </Stack>
          ))}
          {listing.retained.map(([path, bytes]) => (
            <Stack key={path} gap="xs">
              <Text size="sm">Retained copy · {size(bytes)}</Text>
              <PathLabel path={path} />
            </Stack>
          ))}
        </>
      )}
      {busy && (
        <Group justify="center" role="status">
          <Loader size="sm" />
          <Text size="sm">Checking workspaces…</Text>
        </Group>
      )}
      {!busy &&
      (failure ||
        listing?.interrupted ||
        (listing?.initialized && !listing.available)) ? (
        <Alert color="red" role="alert">
          {failure ??
            (listing?.interrupted
              ? "A move was interrupted. Reconnect the hosting accounts to resume."
              : "Reconnect the workspace drive.")}
          {listing &&
            ((listing.initialized && !listing.available) ||
              listing.interrupted) && (
              <Button variant="default" onClick={locate}>
                Locate workspace folder…
              </Button>
            )}
          <Button variant="default" onClick={retry}>
            Retry
          </Button>
        </Alert>
      ) : null}
      <Modal
        opened={Boolean(proposal)}
        onClose={cancel}
        title="Change workspace location"
        centered
      >
        {proposal && listing && (
          <Stack>
            <Text>
              {proposal.count}{" "}
              {proposal.count === 1 ? "workspace" : "workspaces"} ·{" "}
              {size(proposal.bytes)}
            </Text>
            <Stack gap="xs">
              <Text fw={600}>From</Text>
              <PathLabel path={listing.root} />
              <Text fw={600}>To</Text>
              <PathLabel path={proposal.destination} />
            </Stack>
            {listing.items.map((item) => (
              <Text key={item.id} size="sm" className={classes.workspacePath}>
                {item.name} · {item.owner}
              </Text>
            ))}
            <Text size="sm">
              Finish any active work and stop editing files. Agents will pause
              while Chapchoo copies and verifies their files. The originals will
              stay on disk.
            </Text>
            <Group justify="flex-end">
              <Button variant="default" onClick={cancel}>
                Cancel
              </Button>
              <Button onClick={confirm} disabled={busy}>
                {proposal.count ? "Move workspaces" : "Use this folder"}
              </Button>
            </Group>
          </Stack>
        )}
      </Modal>
    </Stack>
  );
}
export const WorkspaceSettings = createReactContainer(
  "WorkspaceSettings",
  useWorkspaceContainer,
  WorkspaceView,
);
interface LocationProps {
  handle: string;
  agent?: string;
  account?: AccountKey;
}
function useLocationContainer({ account, agent, handle }: LocationProps): {
  item: Item | null;
  error?: string;
  open: () => void;
} {
  const [item, setItem] = useState<Item | null>(null);
  const [error, setError] = useState<string>();
  useEffect(() => {
    let current = true;
    const timer = window.setTimeout(
      () => {
        void invoke<Item | null>("workspace_preview", {
          handle,
          agent,
          account,
        })
          .then((result) => {
            if (current) setItem(result);
          })
          .catch(() => {
            if (current) setItem(null);
          });
      },
      agent ? 0 : 180,
    );
    return (): void => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [handle, agent, account]);
  return {
    item,
    error,
    open: (): void => {
      setError(undefined);
      void invoke("workspace_reveal", { id: item?.id }).catch((e: unknown) =>
        setError(failureText(e)),
      );
    },
  };
}
function LocationView({
  item,
  error,
  open,
}: ReturnType<typeof useLocationContainer>): ReactElement {
  return (
    <>
      {item && (
        <Stack gap="xs">
          <Text size="sm" fw={600}>
            {item.id ? "Workspace" : "Expected workspace"}
          </Text>
          <PathLabel path={item.path} />
          {item.id ? (
            <Button variant="default" size="compact-sm" onClick={open}>
              Open in Finder
            </Button>
          ) : (
            <Text c="dimmed" size="xs">
              The folder name may change if it’s already taken.
            </Text>
          )}
          {error && <Alert color="red">{error}</Alert>}
        </Stack>
      )}
    </>
  );
}
export const WorkspaceLocation = createReactContainer(
  "WorkspaceLocation",
  useLocationContainer,
  LocationView,
);
