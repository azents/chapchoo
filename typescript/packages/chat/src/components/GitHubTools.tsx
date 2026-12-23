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
import type { ReactNode } from "react";
import type { useGitHubTools } from "../containers/useGitHubTools";

const permissionNames: Partial<Record<Wire.GitHubPermission, string>> = {
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_CONTENTS]: "Contents",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_ISSUES]: "Issues",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_PULL_REQUESTS]: "Pull requests",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_ACTIONS]: "Actions",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_DISCUSSIONS]: "Discussions",
};
const read = Wire.GitHubAccess.GIT_HUB_ACCESS_READ;
const write = Wire.GitHubAccess.GIT_HUB_ACCESS_WRITE;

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

export function GitHubToolsView({
  state: {
    actor,
    identify,
    selection,
    awaitingComputerProfile,
    error,
    busy,
    editing,
    disconnecting,
    mode,
    computer,
    pat,
    pats,
    patId,
    teamId,
    team,
    apps,
    appId,
    registeringApp,
    appName,
    clientId,
    clientSecret,
    grants,
    grantId,
    signInRequired,
    deviceURL,
    signInPending,
    deviceCode,
    deviceFailed,
    botAppId,
    botKey,
    showBotKey,
    canFindAccess,
    installations,
    installation,
    installationId,
    repositories,
    selectedRepos,
    permissions,
  },
  actions: {
    edit,
    close,
    disconnect,
    setDisconnecting,
    retryLoad,
    setComputerAuthentication,
    chooseMode,
    chooseTeam,
    chooseApp,
    chooseAccount,
    chooseInstallation,
    choosePermission,
    startSignIn,
    loadMoreGrants,
    loadMoreApps,
    loadMoreTokens,
    registerApp,
    addToken,
    loadChoices,
    save,
    setComputer,
    setPat,
    setPatId,
    setRegisteringApp,
    setAppName,
    setClientId,
    setClientSecret,
    setShowBotKey,
    setSelectedRepos,
    changeBotAppId,
    changeBotKey,
    openDeviceURL,
  },
}: ReturnType<typeof useGitHubTools>) {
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
            <Button variant="subtle" size="xs" onClick={retryLoad}>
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
            <Button color="red" loading={busy} onClick={disconnect}>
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
            onChange={chooseMode}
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
                <Button variant="subtle" onClick={loadMoreTokens}>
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
                  onChange={(event) => chooseTeam(event.currentTarget.checked)}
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
                onChange={chooseApp}
              />
              {apps?.nextAfter && (
                <Button variant="subtle" onClick={loadMoreApps}>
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
                    onClick={registerApp}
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
                onChange={chooseAccount}
              />
              {grants?.nextAfter && (
                <Button
                  variant="subtle"
                  onClick={loadMoreGrants}
                  disabled={busy}
                >
                  Load more GitHub accounts
                </Button>
              )}
              {appId && (
                <Button
                  size="xs"
                  variant="light"
                  loading={busy}
                  onClick={startSignIn}
                >
                  {signInRequired ? "Sign in again" : "Sign in to GitHub"}
                </Button>
              )}
              {deviceURL && (
                <Stack gap="xs">
                  <Badge size="lg">{deviceCode}</Badge>
                  <Button
                    component="a"
                    href={deviceURL}
                    target="_blank"
                    rel="noopener noreferrer"
                    onClick={
                      openDeviceURL
                        ? (event) => {
                            event.preventDefault();
                            openDeviceURL();
                          }
                        : undefined
                    }
                  >
                    Open GitHub to enter the code
                  </Button>
                </Stack>
              )}
              {deviceFailed && (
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
                disabled={busy}
                inputMode="numeric"
                value={botAppId}
                onChange={(event) => changeBotAppId(event.currentTarget.value)}
              />
              <Textarea
                label="App private key"
                disabled={busy}
                minRows={3}
                spellCheck={false}
                styles={{
                  input: showBotKey
                    ? undefined
                    : { WebkitTextSecurity: "disc" },
                }}
                autoComplete="off"
                value={botKey}
                onChange={(event) => changeBotKey(event.currentTarget.value)}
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
                disabled={!canFindAccess || busy || signInPending}
                onClick={() => loadChoices(undefined, 1)}
              >
                Find available GitHub access
              </Button>
              {installations && (
                <Select
                  label="GitHub installation"
                  disabled={busy || signInPending}
                  data={installations.installations.map((item) => ({
                    label: item.account,
                    value: item.id.toString(),
                  }))}
                  value={installationId ?? null}
                  onChange={chooseInstallation}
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
                    choosePermission(permission.permission, value)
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
                signInPending ||
                (mode === "pat"
                  ? !patId || Boolean(pat.trim())
                  : !installation ||
                    !selectedRepos.length ||
                    !permissions.length)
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
