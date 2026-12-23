"use client";

import {
  Alert,
  Badge,
  Button,
  Checkbox,
  Group,
  Modal,
  PasswordInput,
  Radio,
  Select,
  Stack,
  Switch,
  Text,
  TextInput,
  Textarea,
  Title,
} from "@mantine/core";
import { GitHubWire as Wire } from "@chapchoo/web-core/github-tools";
import type { GitHubRegistrationScope as Scope } from "@chapchoo/web-core/github-tools";
import type { GitHubClient } from "@chapchoo/web-core/github-tools";
import { useCallback, useEffect, useState } from "react";
import type { ReactNode } from "react";

type Mode = "pat" | "app" | "bot";
type Selection =
  | { kind: "pat"; value: Wire.AgentGitHubPat; revision?: string }
  | { kind: "app"; value: Wire.AgentGitHubApp; revision?: string }
  | { kind: "empty"; revision?: string };
type Source = {
  user?: Wire.GitHubAppUserSelection;
  bot?: Wire.GitHubAppBotSelection;
};
type Device = {
  session: Wire.GitHubDeviceSession;
  scope: Scope;
  registrationId: string;
};
type SettingsProps = {
  agentId: string;
  teamId?: string;
  client: GitHubClient;
  openExternal?: (url: string) => void | Promise<void>;
};

const permissionNames: Partial<Record<Wire.GitHubPermission, string>> = {
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_CONTENTS]: "Contents",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_ISSUES]: "Issues",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_PULL_REQUESTS]: "Pull requests",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_ACTIONS]: "Actions",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_DISCUSSIONS]: "Discussions",
};
const read = Wire.GitHubAccess.GIT_HUB_ACCESS_READ;
const write = Wire.GitHubAccess.GIT_HUB_ACCESS_WRITE;
const personal = { personal: {} };
const textBytes = (value: string) => new TextEncoder().encode(value);

function authenticationSwitch(
  enabled: boolean,
  onChange: (value: boolean) => void,
  disabled: boolean,
): ReactNode {
  return (
    <Switch
      label="Use GitHub authentication on this Computer"
      description="Git, GitHub CLI, and other programs run by this agent can use the credential."
      checked={enabled}
      disabled={disabled}
      onChange={(event) => onChange(event.currentTarget.checked)}
    />
  );
}

export function GitHubTools({
  agentId,
  teamId,
  client,
  openExternal,
}: SettingsProps) {
  const [selection, setSelection] = useState<Selection>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState(false);
  const [disconnecting, setDisconnecting] = useState(false);
  const [mode, setMode] = useState<Mode>("pat");
  const [computer, setComputer] = useState(false);

  const [pat, setPat] = useState("");
  const [pats, setPats] = useState<Wire.GitHubPatGrants>();
  const [patId, setPatId] = useState<string>();

  const [team, setTeam] = useState(false);
  const [apps, setApps] = useState<Wire.GitHubApps>();
  const [appId, setAppId] = useState<string>();
  const [registeringApp, setRegisteringApp] = useState(false);
  const [appName, setAppName] = useState("");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [grants, setGrants] = useState<Wire.GitHubAppGrants>();
  const [grantId, setGrantId] = useState<string>();
  const [device, setDevice] = useState<Device>();
  const [botAppId, setBotAppId] = useState("");
  const [botKey, setBotKey] = useState("");
  const [showBotKey, setShowBotKey] = useState(false);

  const [installations, setInstallations] = useState<Wire.GitHubScopeChoices>();
  const [installationId, setInstallationId] = useState<string>();
  const [repositories, setRepositories] = useState<Wire.GitHubScopeChoices>();
  const [selectedRepos, setSelectedRepos] = useState<string[]>([]);
  const [permissions, setPermissions] = useState<Wire.GitHubPermissionGrant[]>(
    [],
  );
  const scope: Scope = team && teamId ? { teamId } : personal;
  const activeGrant = grants?.items.find((item) => item.id === grantId);
  const installation = installations?.installations.find(
    (item) => item.id.toString() === installationId,
  );

  const retrieve = useCallback(async (): Promise<Selection> => {
    const [patBinding, appBinding] = await Promise.all([
      client("get_pat", { agentId }),
      client("get_app", { agentId }),
    ]);
    if (patBinding.revision !== appBinding.revision) {
      throw new Error("Selection changed during loading");
    }
    if (appBinding.binding) {
      return {
        kind: "app",
        value: appBinding.binding,
        revision: appBinding.revision,
      };
    }
    if (patBinding.binding) {
      return {
        kind: "pat",
        value: patBinding.binding,
        revision: patBinding.revision,
      };
    }
    return { kind: "empty", revision: patBinding.revision };
  }, [agentId, client]);

  useEffect(() => {
    let active = true;
    void retrieve().then(
      (saved) => {
        if (active) setSelection(saved);
      },
      () => {
        if (active)
          setError("Could not load the GitHub connection. Try again.");
      },
    );
    return () => {
      active = false;
    };
  }, [retrieve]);

  const awaitingComputerProfile =
    selection !== undefined &&
    selection.kind !== "empty" &&
    selection.value.computerAuthentication &&
    !selection.value.computerAuthenticationApplied;
  useEffect(() => {
    if (!awaitingComputerProfile || busy || editing) return;
    let current = true;
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "visible") return;
      void retrieve().then(
        (observed) => {
          if (current) setSelection(observed);
        },
        () => undefined,
      );
    }, 5000);
    return () => {
      current = false;
      window.clearInterval(timer);
    };
  }, [awaitingComputerProfile, busy, editing, retrieve]);

  useEffect(() => {
    if (!editing || mode !== "app") return;
    let active = true;
    void client("list_apps", {
      scope: team && teamId ? { teamId } : personal,
    }).then(
      (result) => {
        if (active) setApps(result);
      },
      () => {
        if (active)
          setError(
            "Could not load GitHub Apps. Switch connection scope or try again.",
          );
      },
    );
    return () => {
      active = false;
    };
  }, [client, editing, mode, team, teamId]);

  useEffect(() => {
    if (!editing || mode !== "app" || !appId) return;
    let active = true;
    void client("list_grants", {
      scope: team && teamId ? { teamId } : personal,
      registrationId: appId,
    }).then(
      (result) => {
        if (active) setGrants(result);
      },
      () => {
        if (active) setError("Could not load accounts for this GitHub App.");
      },
    );
    return () => {
      active = false;
    };
  }, [appId, client, editing, mode, team, teamId]);

  useEffect(() => {
    if (!device || !editing) return;
    const request = {
      scope: device.scope,
      registrationId: device.registrationId,
      sessionId: device.session.id,
    };
    if (device.session.authorized) {
      const { grantId: id } = device.session.authorized;
      let active = true;
      void client("list_grants", request).then(
        (result) => {
          if (!active) return;
          setGrants(result);
          setGrantId(id);
          setDevice(undefined);
        },
        () => {
          if (active)
            setError(
              "Sign-in succeeded. Refresh accounts to select the connection.",
            );
        },
      );
      return () => {
        active = false;
      };
    }
    if (device.session.failed !== undefined || device.session.cancelled) return;
    const next = device.session.pending?.nextPollAt;
    const proposed = next
      ? Number(next.seconds) * 1000 + next.nanos / 1_000_000
      : Date.now() + 1000;
    let active = true;
    const timer = setTimeout(
      () => {
        void client("poll_device", request).then(
          (result) => {
            if (active) setDevice({ ...device, session: result });
          },
          () => {
            if (active) {
              setError(
                "Could not check GitHub sign-in. Start again or check your connection.",
              );
              setDevice(undefined);
            }
          },
        );
      },
      Math.max(500, proposed - Date.now()),
    );
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [client, device, editing]);

  function run(action: () => Promise<void>, message: string) {
    if (busy) return;
    setBusy(true);
    setError(undefined);
    void action()
      .catch(() => setError(message))
      .finally(() => setBusy(false));
  }

  function clearScope() {
    setInstallations(undefined);
    setInstallationId(undefined);
    setRepositories(undefined);
    setSelectedRepos([]);
    setPermissions([]);
  }

  function close() {
    const previous = device;
    setEditing(false);
    setRegisteringApp(false);
    setDevice(undefined);
    setPat("");
    setClientSecret("");
    setBotKey("");
    setShowBotKey(false);
    clearScope();
    if (
      previous &&
      !previous.session.authorized &&
      previous.session.failed === undefined
    ) {
      void client("cancel_device", {
        registrationId: previous.registrationId,
        scope: previous.scope,
        sessionId: previous.session.id,
      }).catch(() => {});
    }
  }

  function edit() {
    if (!selection) return;
    setMode(
      selection.kind === "app" ? (selection.value.bot ? "bot" : "app") : "pat",
    );
    setComputer(
      selection.kind === "empty"
        ? false
        : selection.value.computerAuthentication,
    );
    setPatId(selection.kind === "pat" ? selection.value.grant?.id : undefined);
    setError(undefined);
    setEditing(true);
    void client("list_pats", {}).then(setPats, () =>
      setError("Could not load saved access tokens."),
    );
  }

  function createSource(): Source | undefined {
    if (mode === "app" && appId && activeGrant && !activeGrant.signInRequired) {
      return {
        user: {
          registrationScope: scope,
          registrationId: appId,
          grantId: activeGrant.id,
        },
      };
    }
    if (mode === "bot" && /^[1-9]\d{0,18}$/u.test(botAppId) && botKey.trim()) {
      return {
        bot: { appId: BigInt(botAppId), privateKey: textBytes(botKey.trim()) },
      };
    }
    return undefined;
  }

  function loadChoices(repository: bigint | undefined, page: number) {
    const source = createSource();
    if (!source) return;
    run(async () => {
      const result = await client("scope_choices", {
        agentId,
        installationId: repository ?? 0n,
        page,
        ...source,
      });
      if (repository) {
        setRepositories((current) =>
          page > 1 && current
            ? {
                ...result,
                repositories: [...current.repositories, ...result.repositories],
              }
            : result,
        );
      } else {
        setInstallations((current) =>
          page > 1 && current
            ? {
                ...result,
                installations: [
                  ...current.installations,
                  ...result.installations,
                ],
              }
            : result,
        );
      }
    }, "Could not load GitHub access. Check the selected account and try again.");
  }

  async function confirmChange(
    requestId: string,
    write: () => Promise<unknown>,
  ) {
    try {
      await write();
    } catch (failure) {
      const observed = await client("integration_result", {
        agentId,
        requestId,
      });
      if (!observed.receipt) throw failure;
    }
    return retrieve();
  }

  function addToken() {
    const token = pat.trim();
    if (!token) return;
    run(async () => {
      const grant = await client("register_pat", {
        requestId: crypto.randomUUID(),
        token: textBytes(token),
      });
      setPat("");
      setPatId(grant.id);
      setPats((current) => ({
        ...current,
        items: [
          grant,
          ...(current?.items.filter((item) => item.id !== grant.id) ?? []),
        ],
      }));
    }, "Could not verify this personal access token. Check it in GitHub and try again.");
  }

  function setComputerAuthentication(enabled: boolean) {
    if (!selection?.revision || selection.kind === "empty") return;
    const requestId = crypto.randomUUID();
    const priorRevision = selection.revision;
    run(async () => {
      setSelection(
        await confirmChange(requestId, () =>
          client("change_pat", {
            agentId,
            priorRevision,
            requestId,
            computerAuthentication: { enabled },
          }),
        ),
      );
    }, "Could not save Computer authentication. Refresh the connection and try again.");
  }

  function save() {
    if (!selection) return;
    const priorRevision = selection.revision;
    const requestId = crypto.randomUUID();
    run(async () => {
      let saved: Selection;
      if (mode === "pat") {
        if (!patId || pat.trim()) return;
        const grantId = patId;
        saved = await confirmChange(requestId, () =>
          client("change_pat", {
            agentId,
            priorRevision,
            requestId,
            select: { grantId, computerAuthentication: computer },
          }),
        );
      } else {
        const source = createSource();
        if (
          !source ||
          !installation ||
          !selectedRepos.length ||
          !permissions.length
        )
          return;
        saved = await confirmChange(requestId, () =>
          client("select_app", {
            ...source,
            agentId,
            priorRevision,
            requestId,
            installationId: installation.id,
            computerAuthentication: computer,
            repositoryAccess: {
              accountId: installation.accountId,
              repositoryIds: selectedRepos.map(BigInt),
              permissions,
            },
          }),
        );
      }
      setSelection(saved);
      close();
    }, "Could not save the connection. Check your GitHub access and try again.");
  }

  const actor =
    selection?.kind === "pat"
      ? selection.value.grant?.login
      : selection?.kind === "app"
        ? selection.value.login
        : undefined;
  const identify =
    selection?.kind === "app" && selection.value.bot
      ? "The agent acts as a GitHub bot"
      : "The agent acts as you";
  const deviceURL =
    device?.session.pending?.verificationUri ===
    "https://github.com/login/device"
      ? device.session.pending.verificationUri
      : undefined;

  return (
    <Stack gap="sm" aria-label="GitHub tools">
      <Group justify="space-between" align="start">
        <Stack gap={2}>
          <Title order={3} size="h5">
            GitHub
          </Title>
          {actor && (
            <Text size="sm">
              {identify} · @{actor}
            </Text>
          )}
          {selection && selection.kind !== "empty" && (
            <Text size="sm" c="dimmed">
              {selection.kind === "pat"
                ? "Personal access token"
                : selection.value.bot
                  ? "GitHub App installation"
                  : "GitHub App sign-in"}
            </Text>
          )}
        </Stack>
        {selection && (
          <Group gap="xs">
            <Button size="xs" onClick={edit}>
              {actor ? "Manage GitHub" : "Connect GitHub"}
            </Button>
            {actor && (
              <Button
                size="xs"
                variant="subtle"
                color="red"
                onClick={() => setDisconnecting(true)}
              >
                Disconnect
              </Button>
            )}
          </Group>
        )}
      </Group>
      {selection && selection.kind !== "empty" && !editing
        ? authenticationSwitch(
            selection.value.computerAuthentication,
            setComputerAuthentication,
            busy || !selection.revision,
          )
        : null}
      {awaitingComputerProfile && !editing ? (
        <Text size="sm" c="dimmed">
          Saved. Applies before the next task when the Computer is ready.
        </Text>
      ) : null}
      {error && !editing && (
        <Alert color="red" role="alert">
          {error}{" "}
          {!selection && (
            <Button
              variant="subtle"
              size="xs"
              onClick={() =>
                run(
                  async () => setSelection(await retrieve()),
                  "Could not load the GitHub connection.",
                )
              }
            >
              Retry
            </Button>
          )}
        </Alert>
      )}
      <Modal
        opened={disconnecting}
        onClose={() => {
          if (!busy) setDisconnecting(false);
        }}
        title="Disconnect GitHub"
      >
        <Stack>
          <Text>Remove this agent’s connection to @{actor}?</Text>
          <Group justify="flex-end">
            <Button
              variant="default"
              disabled={busy}
              onClick={() => setDisconnecting(false)}
            >
              Cancel
            </Button>
            <Button
              color="red"
              loading={busy}
              onClick={() =>
                run(async () => {
                  const requestId = crypto.randomUUID();
                  setSelection(
                    await confirmChange(requestId, () =>
                      client("change_pat", {
                        agentId,
                        requestId,
                        priorRevision: selection?.revision,
                        disconnect: {},
                      }),
                    ),
                  );
                  setDisconnecting(false);
                }, "Could not disconnect GitHub. Try again.")
              }
            >
              Disconnect
            </Button>
          </Group>
        </Stack>
      </Modal>
      <Modal
        opened={editing}
        onClose={() => {
          if (!busy) close();
        }}
        title="Connect GitHub"
        size="lg"
      >
        <Stack gap="md">
          <Radio.Group
            label="Activity identity"
            value={mode}
            onChange={(next) => {
              if (next === "pat" || next === "app" || next === "bot") {
                setMode(next);
                clearScope();
              }
            }}
          >
            <Stack mt="xs" gap="xs">
              <Radio
                value="pat"
                label="The agent acts as you using a personal access token"
                disabled={busy}
              />
              <Radio
                value="app"
                label="The agent acts as you using GitHub App sign-in"
                disabled={busy}
              />
              <Radio
                value="bot"
                label="The agent acts as a GitHub bot"
                disabled={busy}
              />
            </Stack>
          </Radio.Group>
          {mode === "pat" && (
            <>
              <Select
                label="Saved GitHub account"
                value={patId ?? null}
                onChange={(value) => {
                  setPat("");
                  setPatId(value ?? undefined);
                }}
                data={
                  pats?.items.map((entry) => ({
                    value: entry.id,
                    label: `@${entry.login}`,
                  })) ?? []
                }
              />
              {pats?.nextAfter && (
                <Button
                  variant="subtle"
                  onClick={() =>
                    run(async () => {
                      const result = await client("list_pats", {
                        after: pats.nextAfter,
                      });
                      setPats({
                        ...result,
                        items: [...pats.items, ...result.items],
                      });
                    }, "Could not load saved accounts.")
                  }
                >
                  Load more accounts
                </Button>
              )}
              <PasswordInput
                label="New personal access token"
                autoComplete="off"
                value={pat}
                onChange={(event) => setPat(event.currentTarget.value)}
              />
              <Button
                size="xs"
                variant="light"
                onClick={addToken}
                disabled={!pat.trim() || busy}
              >
                Verify access token
              </Button>
              <Text size="sm">
                The agent receives the permissions already granted to this
                token. To change access, edit or replace the token in GitHub.
              </Text>
            </>
          )}
          {mode === "app" && (
            <>
              <Text size="sm" c="dimmed">
                GitHub limits a user connection to both the app and your own
                access. The permission choices show the app’s limits. GitHub
                checks your repository access when you save.
              </Text>
              {teamId && (
                <Switch
                  label="Use a shared Team GitHub App"
                  checked={team}
                  onChange={(event) => {
                    setTeam(event.currentTarget.checked);
                    setApps(undefined);
                    setAppId(undefined);
                    setGrants(undefined);
                    setGrantId(undefined);
                    clearScope();
                  }}
                />
              )}
              <Select
                label="GitHub App"
                data={
                  apps?.items.map((app) => ({
                    value: app.id,
                    label: app.name,
                  })) ?? []
                }
                value={appId ?? null}
                onChange={(value) => {
                  setAppId(value ?? undefined);
                  setGrants(undefined);
                  setGrantId(undefined);
                  clearScope();
                }}
              />
              {apps?.nextAfter && (
                <Button
                  variant="subtle"
                  onClick={() =>
                    run(async () => {
                      const result = await client("list_apps", {
                        scope,
                        after: apps.nextAfter,
                      });
                      setApps({
                        ...result,
                        items: [...apps.items, ...result.items],
                      });
                    }, "Could not load GitHub Apps.")
                  }
                >
                  Load more apps
                </Button>
              )}
              <Button
                size="xs"
                variant="subtle"
                onClick={() => setRegisteringApp(!registeringApp)}
              >
                Register a GitHub App
              </Button>
              {registeringApp && (
                <Stack gap="xs">
                  <TextInput
                    label="App name"
                    value={appName}
                    onChange={(event) => setAppName(event.currentTarget.value)}
                  />
                  <TextInput
                    label="Client ID"
                    value={clientId}
                    onChange={(event) => setClientId(event.currentTarget.value)}
                  />
                  <PasswordInput
                    label="Client secret"
                    autoComplete="off"
                    value={clientSecret}
                    onChange={(event) =>
                      setClientSecret(event.currentTarget.value)
                    }
                  />
                  <Button
                    disabled={
                      !appName.trim() ||
                      !clientId.trim() ||
                      !clientSecret ||
                      busy
                    }
                    onClick={() =>
                      run(async () => {
                        const app = await client("save_app", {
                          scope,
                          requestId: crypto.randomUUID(),
                          name: appName.trim(),
                          clientId: clientId.trim(),
                          clientSecret: textBytes(clientSecret),
                          replace: undefined,
                        });
                        setClientSecret("");
                        setApps((current) => ({
                          items: [...(current?.items ?? []), app],
                          nextAfter: current?.nextAfter,
                        }));
                        setAppId(app.id);
                        setRegisteringApp(false);
                      }, "Could not register the app. Check the credentials and your Team role.")
                    }
                  >
                    Save app
                  </Button>
                </Stack>
              )}
              <Select
                label="GitHub account"
                value={grantId ?? null}
                data={
                  grants?.items.map((item) => ({
                    value: item.id,
                    label: `@${item.login}${item.signInRequired ? " · Sign-in required" : ""}`,
                  })) ?? []
                }
                onChange={(value) => {
                  setGrantId(value ?? undefined);
                  clearScope();
                }}
              />
              {appId && (
                <Button
                  size="xs"
                  variant="light"
                  loading={busy}
                  onClick={() =>
                    run(async () => {
                      const session = await client("start_device", {
                        scope,
                        registrationId: appId,
                        requestId: crypto.randomUUID(),
                        reauthorizeGrantId: activeGrant?.signInRequired
                          ? activeGrant.id
                          : undefined,
                      });
                      setDevice({ session, scope, registrationId: appId });
                    }, "Could not start GitHub sign-in. Confirm that the app has device flow enabled.")
                  }
                >
                  {activeGrant?.signInRequired
                    ? "Sign in again"
                    : "Sign in to GitHub"}
                </Button>
              )}
              {deviceURL && (
                <Stack gap="xs">
                  <Badge size="lg">{device?.session.pending?.userCode}</Badge>
                  <Button
                    component="a"
                    href={deviceURL}
                    target="_blank"
                    rel="noopener noreferrer"
                    onClick={
                      openExternal
                        ? (event) => {
                            event.preventDefault();
                            void openExternal(deviceURL);
                          }
                        : undefined
                    }
                  >
                    Open GitHub to enter the code
                  </Button>
                </Stack>
              )}
              {device?.session.failed !== undefined && (
                <Alert color="red">
                  GitHub sign-in ended. Start a new sign-in to connect this
                  account.
                </Alert>
              )}
            </>
          )}
          {mode === "bot" && (
            <>
              <TextInput
                label="GitHub App ID"
                inputMode="numeric"
                value={botAppId}
                onChange={(event) => {
                  setBotAppId(event.currentTarget.value);
                  clearScope();
                }}
              />
              <Textarea
                label="App private key"
                minRows={3}
                spellCheck={false}
                styles={{
                  input: showBotKey
                    ? undefined
                    : { WebkitTextSecurity: "disc" },
                }}
                autoComplete="off"
                value={botKey}
                onChange={(event) => {
                  setBotKey(event.currentTarget.value);
                  clearScope();
                }}
              />
              <Checkbox
                label="Show private key"
                checked={showBotKey}
                onChange={(event) => setShowBotKey(event.currentTarget.checked)}
              />
              <Text size="sm">
                Paste the GitHub App PEM key. This connection belongs to this
                agent.
              </Text>
            </>
          )}
          {mode !== "pat" && (
            <>
              <Button
                variant="light"
                disabled={!createSource() || busy}
                onClick={() => loadChoices(undefined, 1)}
              >
                Find available GitHub access
              </Button>
              {installations && (
                <Select
                  label="GitHub installation"
                  data={installations.installations.map((item) => ({
                    label: item.account,
                    value: item.id.toString(),
                  }))}
                  value={installationId ?? null}
                  onChange={(value) => {
                    setInstallationId(value ?? undefined);
                    setRepositories(undefined);
                    setSelectedRepos([]);
                    setPermissions([]);
                    if (value) loadChoices(BigInt(value), 1);
                  }}
                />
              )}
              {installations && installations.nextPage > 0 && (
                <Button
                  size="xs"
                  variant="subtle"
                  onClick={() => loadChoices(undefined, installations.nextPage)}
                >
                  More installations
                </Button>
              )}
              {repositories && (
                <Checkbox.Group
                  label="Repositories"
                  value={selectedRepos}
                  onChange={setSelectedRepos}
                >
                  <Stack
                    gap="xs"
                    mt="xs"
                    mah={170}
                    style={{ overflowY: "auto" }}
                  >
                    {repositories.repositories.map((repo) => (
                      <Checkbox
                        key={repo.id.toString()}
                        value={repo.id.toString()}
                        label={repo.fullName}
                      />
                    ))}
                  </Stack>
                </Checkbox.Group>
              )}
              {repositories && installation && repositories.nextPage > 0 && (
                <Button
                  size="xs"
                  variant="subtle"
                  onClick={() =>
                    loadChoices(installation.id, repositories.nextPage)
                  }
                >
                  More repositories
                </Button>
              )}
              {installation?.permissions.map((permission) => (
                <Select
                  key={permission.permission}
                  label={permissionNames[permission.permission]}
                  value={String(
                    permissions.find(
                      (item) => item.permission === permission.permission,
                    )?.access ?? 0,
                  )}
                  data={[
                    { label: "No access", value: "0" },
                    { label: "Read", value: String(read) },
                    ...(permission.access === write
                      ? [{ label: "Read and write", value: String(write) }]
                      : []),
                  ]}
                  onChange={(value) =>
                    setPermissions((items) => {
                      const rest = items.filter(
                        (item) => item.permission !== permission.permission,
                      );
                      const access =
                        value === String(read)
                          ? read
                          : value === String(write)
                            ? write
                            : undefined;
                      return access === undefined
                        ? rest
                        : [
                            ...rest,
                            { permission: permission.permission, access },
                          ];
                    })
                  }
                />
              ))}
              {permissions.some(
                (permission) => permission.access === write,
              ) && (
                <Text size="sm">
                  GitHub bundles actions into write permissions, including
                  deletion or merging where the selected permissions allow them.
                </Text>
              )}
              {installations?.actorLogin && (
                <Text size="sm">
                  Activity will appear as @{installations.actorLogin}.
                </Text>
              )}
            </>
          )}
          {authenticationSwitch(computer, setComputer, busy)}
          {error && (
            <Alert role="alert" color="red">
              {error}
            </Alert>
          )}
          <Group justify="flex-end">
            <Button variant="default" onClick={close} disabled={busy}>
              Cancel
            </Button>
            <Button
              loading={busy}
              disabled={
                mode === "pat"
                  ? !patId || Boolean(pat.trim())
                  : !installation ||
                    !selectedRepos.length ||
                    !permissions.length
              }
              onClick={save}
            >
              Save GitHub connection
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Stack>
  );
}
