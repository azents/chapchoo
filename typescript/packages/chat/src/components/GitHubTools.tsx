"use client";
import { RetryNotice } from "@chapchoo/ui/Feedback";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";

import {
  Alert,
  Badge,
  Button,
  Checkbox,
  Group,
  Modal,
  Box,
  Divider,
  Paper,
  NativeSelect,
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
import { ResponsiveDialog } from "@chapchoo/ui/ResponsiveDialog";
import type { ReactNode } from "react";
import type { useGitHubTools } from "../containers/useGitHubTools";

function GitHubMark() {
  return (
    <svg
      width={28}
      height={28}
      style={{ flexShrink: 0 }}
      viewBox="0 0 16 16"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82A7.65 7.65 0 0 1 8 3.86c.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8Z" />
    </svg>
  );
}
const permissionNames: Partial<Record<Wire.GitHubPermission, string>> = {
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_CONTENTS]: "Contents",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_ISSUES]: "Issues",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_PULL_REQUESTS]: "Pull requests",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_ACTIONS]: "Actions",
  [Wire.GitHubPermission.GIT_HUB_PERMISSION_DISCUSSIONS]: "Discussions",
};
const read = Wire.GitHubAccess.GIT_HUB_ACCESS_READ;
const write = Wire.GitHubAccess.GIT_HUB_ACCESS_WRITE;

type Translator = ReturnType<typeof useGitHubTools>["state"]["t"];
function permissionHint(p: Wire.GitHubPermission, w: boolean, t: Translator) {
  switch (p) {
    case Wire.GitHubPermission.GIT_HUB_PERMISSION_CONTENTS:
      return w
        ? t("Delete files, merge PRs and publish releases")
        : t("Code, commits and releases");
    case Wire.GitHubPermission.GIT_HUB_PERMISSION_ISSUES:
      return w
        ? t("Edit and close issues, add comments")
        : t("Issues and comments");
    case Wire.GitHubPermission.GIT_HUB_PERMISSION_PULL_REQUESTS:
      return w
        ? t("Open PRs and submit reviews")
        : t("Pull requests and reviews");
    case Wire.GitHubPermission.GIT_HUB_PERMISSION_ACTIONS:
      return w ? t("Run and rerun workflows") : t("Workflow runs and logs");
    default:
      return w
        ? t("Create and edit discussions and comments")
        : t("Discussions and comments");
  }
}
function authenticationSwitch(
  enabled: boolean,
  onChange: (value: boolean) => void,
  disabled: boolean,
  t: Translator,
): ReactNode {
  return (
    <Switch
      labelPosition="left"
      label={t("Use GitHub authentication on this Computer")}
      description={t(
        "Git, GitHub CLI, and other programs run by this agent can use the credential.",
      )}
      checked={enabled}
      disabled={disabled}
      onChange={(event) => onChange(event.currentTarget.checked)}
    />
  );
}

export function GitHubToolsView({
  state: {
    actor,
    t,
    mobile,
    step,
    query,
    chosen,
    draftActor,
    visibleRepos,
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
    setComputerAuthentication,
    edit,
    setStep,
    setQuery,
    close,
    disconnect,
    setDisconnecting,
    retryLoad,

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
  const method =
    mode === "pat"
      ? t("Personal access token")
      : mode === "bot"
        ? t("GitHub App installation")
        : team
          ? t("Team GitHub App · OAuth")
          : t("Personal GitHub App · OAuth");
  const selected =
    selection?.kind === "pat"
      ? t("Personal access token")
      : selection?.kind === "app"
        ? selection.value.bot
          ? t("GitHub App installation")
          : t("GitHub App sign-in")
        : null;
  const title =
    step === "repos"
      ? t("Choose repositories")
      : step === "permissions"
        ? t("Token permissions")
        : step === "review"
          ? t("Review connection")
          : t("Connect GitHub");
  const summary = (
    <Stack gap={4}>
      <Group justify="space-between">
        <Text size="sm" fw={600}>
          {t("Repositories")} · {selectedRepos.length}
        </Text>
        <Button
          size="xs"
          variant="default"
          disabled={busy}
          onClick={() => setStep("repos")}
        >
          {t("Change repositories")}
        </Button>
      </Group>
      <Text size="sm" c="dimmed" style={{ overflowWrap: "anywhere" }}>
        {chosen.join(" · ")}
      </Text>
    </Stack>
  );
  return (
    <Stack gap="sm" aria-label={t("GitHub tools")}>
      <Paper variant="row" p="sm">
        <Group wrap="nowrap" gap="sm">
          <GitHubMark />
          <Box flex={1} miw={0}>
            <Title order={3} size="sm">
              {t("GitHub")}
            </Title>
            <Text
              size="xs"
              c="dimmed"
              role="status"
              style={{ overflowWrap: "anywhere" }}
            >
              {actor
                ? [
                    "@" + actor,
                    selected,
                    selection?.kind === "app"
                      ? t("Repositories") +
                        " · " +
                        (selection.value.repositoryAccess?.repositoryIds
                          .length ?? 0)
                      : t("Existing token permissions"),
                    selection?.kind !== "empty" &&
                    selection?.value.computerAuthentication
                      ? t("Computer authentication")
                      : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")
                : t("Search code, manage issues and review pull requests")}
            </Text>
          </Box>
          {selection && (
            <Button size="xs" disabled={busy} onClick={edit}>
              {actor ? t("Manage GitHub") : t("Connect GitHub")}
            </Button>
          )}
        </Group>
      </Paper>
      {selection &&
        selection.kind !== "empty" &&
        !editing &&
        authenticationSwitch(
          selection.value.computerAuthentication,
          setComputerAuthentication,
          busy || !selection.revision,
          t,
        )}
      {awaitingComputerProfile && !editing ? (
        <Text size="sm" c="dimmed">
          {t("Saved. Applies before the next task when the Computer is ready.")}
        </Text>
      ) : null}
      {error &&
        !editing &&
        (selection ? (
          <Alert color="red" role="alert">
            {t(error)}
          </Alert>
        ) : (
          <RetryNotice
            message={t(error)}
            retryLabel={t("Retry")}
            onRetry={retryLoad}
            disabled={busy}
          />
        ))}
      <Modal
        opened={disconnecting}
        onClose={() => {
          if (!busy) setDisconnecting(false);
        }}
        title={t("Disconnect GitHub")}
      >
        <Stack>
          {error && (
            <Alert color="red" role="alert">
              {t(error)}
            </Alert>
          )}
          <Text>
            {t("Disconnect GitHub?")} @{actor}
          </Text>
          <Group justify="flex-end">
            <Button
              variant="default"
              disabled={busy}
              onClick={() => setDisconnecting(false)}
            >
              {t("Cancel")}
            </Button>
            <Button color="red" loading={busy} onClick={disconnect}>
              {t("Disconnect")}
            </Button>
          </Group>
        </Stack>
      </Modal>
      <ResponsiveDialog
        opened={editing && !disconnecting}
        onClose={close}
        locked={busy}
        mobile={mobile}
        title={title}
        closeLabel={t("Close")}
      >
        <Stack gap="md" key={step}>
          {step === "account" ? (
            <>
              <Text size="sm">{t("How should this agent act on GitHub?")}</Text>
              <Radio.Group
                value={mode === "app" && team ? "team" : mode}
                onChange={(value) => {
                  if ((value === "team") !== team) chooseTeam(value === "team");
                  chooseMode(value === "team" ? "app" : value);
                }}
                aria-label={t("Activity identity")}
              >
                <Stack gap="xs">
                  {["pat", "app", ...(teamId ? ["team"] : []), "bot"].map(
                    (value) => {
                      const label =
                        value === "pat"
                          ? t("Personal access token")
                          : value === "bot"
                            ? t("GitHub App installation")
                            : value === "team"
                              ? t("Team GitHub App · OAuth")
                              : t("Personal GitHub App · OAuth");
                      return (
                        <Radio.Card
                          key={value}
                          value={value}
                          disabled={busy}
                          p="sm"
                          radius="md"
                          aria-label={label}
                          style={{
                            borderColor:
                              (mode === "app" && team ? "team" : mode) === value
                                ? "var(--mantine-primary-color-filled)"
                                : undefined,
                          }}
                        >
                          <Group wrap="nowrap">
                            <Box flex={1}>
                              <Text size="sm" fw={600}>
                                {label}
                              </Text>
                              <Text size="xs" c="dimmed">
                                {value === "bot"
                                  ? t("The agent acts as a GitHub bot")
                                  : t("The agent acts as you")}
                              </Text>
                            </Box>
                            <Radio.Indicator />
                          </Group>
                        </Radio.Card>
                      );
                    },
                  )}
                </Stack>
              </Radio.Group>
              <Divider />
              {mode === "pat" && (
                <>
                  <Select
                    label={t("Saved GitHub account")}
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
                    <Button variant="default" onClick={loadMoreTokens}>
                      {t("Load more accounts")}
                    </Button>
                  )}
                  <PasswordInput
                    label={t("New personal access token")}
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
                    {t("Verify access token")}
                  </Button>
                  <Text size="sm">
                    {t(
                      "The agent receives the permissions already granted to this token. To change access, edit or replace the token in GitHub.",
                    )}
                  </Text>
                </>
              )}
              {mode === "app" && (
                <>
                  <Text size="sm" c="dimmed">
                    {t(
                      "GitHub limits a user connection to both the app and your own access. The permission choices show the app’s limits. GitHub checks your repository access when you save.",
                    )}
                  </Text>
                  <Select
                    label={t("GitHub App")}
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
                    <Button variant="default" onClick={loadMoreApps}>
                      {t("Load more apps")}
                    </Button>
                  )}
                  <Paper withBorder p="md">
                    <Button
                      variant="default"
                      aria-expanded={registeringApp}
                      rightSection={
                        <NavigationIcon
                          name={registeringApp ? "down" : "forward"}
                          size="sm"
                        />
                      }
                      onClick={() => setRegisteringApp(!registeringApp)}
                    >
                      {t("Register a GitHub App")}
                    </Button>
                    {registeringApp && (
                      <Stack gap="md" mt="md">
                        <TextInput
                          label={t("App name")}
                          value={appName}
                          onChange={(event) =>
                            setAppName(event.currentTarget.value)
                          }
                        />
                        <TextInput
                          label={t("Client ID")}
                          value={clientId}
                          onChange={(event) =>
                            setClientId(event.currentTarget.value)
                          }
                        />
                        <PasswordInput
                          label={t("Client secret")}
                          autoComplete="off"
                          value={clientSecret}
                          onChange={(event) =>
                            setClientSecret(event.currentTarget.value)
                          }
                        />
                        <Group justify="flex-end">
                          <Button
                            variant="default"
                            disabled={
                              !appName.trim() ||
                              !clientId.trim() ||
                              !clientSecret ||
                              busy
                            }
                            onClick={registerApp}
                          >
                            {t("Save app")}
                          </Button>
                        </Group>
                      </Stack>
                    )}
                  </Paper>
                  <Select
                    label={t("GitHub account")}
                    value={grantId ?? null}
                    data={
                      grants?.items.map((item) => ({
                        value: item.id,
                        label: `@${item.login}${item.signInRequired ? " · " + t("Sign-in required") : ""}`,
                      })) ?? []
                    }
                    onChange={chooseAccount}
                  />
                  {grants?.nextAfter && (
                    <Button
                      variant="default"
                      onClick={loadMoreGrants}
                      disabled={busy}
                    >
                      {t("Load more GitHub accounts")}
                    </Button>
                  )}
                  {appId && (
                    <Button
                      size="xs"
                      variant="light"
                      loading={busy}
                      onClick={startSignIn}
                    >
                      {signInRequired
                        ? t("Sign in again")
                        : t("Sign in to GitHub")}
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
                        {t("Open GitHub to enter the code")}
                      </Button>
                    </Stack>
                  )}
                  {deviceFailed && (
                    <Alert color="red">
                      {t(
                        "GitHub sign-in ended. Start a new sign-in to connect this account.",
                      )}
                    </Alert>
                  )}
                </>
              )}
              {mode === "bot" && (
                <>
                  <TextInput
                    label={t("GitHub App ID")}
                    disabled={busy}
                    inputMode="numeric"
                    value={botAppId}
                    onChange={(event) =>
                      changeBotAppId(event.currentTarget.value)
                    }
                  />
                  <Textarea
                    label={t("App private key")}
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
                    onChange={(event) =>
                      changeBotKey(event.currentTarget.value)
                    }
                  />
                  <Checkbox
                    label={t("Show private key")}
                    checked={showBotKey}
                    onChange={(event) =>
                      setShowBotKey(event.currentTarget.checked)
                    }
                  />
                  <Text size="sm">
                    {t(
                      "Paste the GitHub App PEM key. This connection belongs to this agent.",
                    )}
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
                    {t("Find available GitHub access")}
                  </Button>
                </>
              )}
            </>
          ) : (
            <>
              <Group wrap="nowrap">
                <GitHubMark />
                <Box flex={1} miw={0}>
                  <Text size="sm" fw={600}>
                    {draftActor ? "@" + draftActor : method}
                  </Text>
                  {draftActor && (
                    <Text size="xs" c="dimmed">
                      {method}
                    </Text>
                  )}
                </Box>
                <Button
                  variant="default"
                  size="xs"
                  disabled={busy}
                  onClick={() => setStep("account")}
                >
                  {t("Change account")}
                </Button>
              </Group>
              <Divider />
              {step === "repos" && (
                <>
                  {installations && (
                    <Select
                      label={t("GitHub installation")}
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
                      variant="default"
                      onClick={() =>
                        loadChoices(undefined, installations.nextPage)
                      }
                    >
                      {t("More installations")}
                    </Button>
                  )}
                  {repositories && (
                    <>
                      <Group justify="space-between">
                        <Text size="sm">
                          {t("Selected")} · {selectedRepos.length}
                        </Text>
                      </Group>
                      <TextInput
                        placeholder={t("Search repositories")}
                        aria-label={t("Search repositories")}
                        value={query}
                        onChange={(e) => setQuery(e.currentTarget.value)}
                      />
                      {!visibleRepos.length &&
                        !repositories.nextPage &&
                        (installation && !repositories.repositories.length ? (
                          <RetryNotice
                            empty
                            message={t("No repositories found")}
                            retryLabel={t("Retry")}
                            disabled={busy || signInPending}
                            onRetry={() => loadChoices(installation.id, 1)}
                          />
                        ) : (
                          <Text size="sm">{t("No repositories found")}</Text>
                        ))}
                    </>
                  )}
                  {repositories && (
                    <Checkbox.Group
                      label={t("Repositories")}
                      value={selectedRepos}
                      onChange={setSelectedRepos}
                    >
                      <Stack
                        gap="xs"
                        mt="xs"
                        mah={170}
                        style={{ overflowY: "auto" }}
                      >
                        {visibleRepos.map((repo) => (
                          <Checkbox
                            key={repo.id.toString()}
                            value={repo.id.toString()}
                            label={repo.fullName}
                          />
                        ))}
                      </Stack>
                    </Checkbox.Group>
                  )}
                  {repositories &&
                    installation &&
                    repositories.nextPage > 0 && (
                      <Button
                        size="xs"
                        variant="default"
                        onClick={() =>
                          loadChoices(installation.id, repositories.nextPage)
                        }
                      >
                        {t("More repositories")}
                      </Button>
                    )}
                </>
              )}
              {(step === "permissions" || step === "review") &&
                mode !== "pat" && (
                  <>
                    {summary}
                    <Divider />
                    <Group justify="space-between">
                      <Text size="sm" fw={600}>
                        {t("Token permissions")}
                      </Text>
                      {step === "review" && (
                        <Button
                          disabled={busy}
                          variant="default"
                          size="xs"
                          onClick={() => setStep("permissions")}
                        >
                          {t("Change permissions")}
                        </Button>
                      )}
                    </Group>
                    {installation?.permissions.map((grant) => {
                      const name = permissionNames[grant.permission];
                      const access = permissions.find(
                        (x) => x.permission === grant.permission,
                      )?.access;
                      if (!name || (!access && step === "review")) return null;
                      return (
                        <Group
                          key={grant.permission}
                          justify="space-between"
                          gap="xs"
                        >
                          <Box flex={1}>
                            <Text size="sm" fw={500}>
                              {t(name)}
                            </Text>
                            <Text size="xs" c="dimmed">
                              {permissionHint(
                                grant.permission,
                                access === write,
                                t,
                              )}
                            </Text>
                          </Box>
                          {step === "review" ? (
                            <Text size="sm">
                              {access === write
                                ? t("Read and write")
                                : t("Read")}
                            </Text>
                          ) : (
                            <NativeSelect
                              aria-label={t(name)}
                              value={String(access ?? 0)}
                              data={[
                                { label: t("No access"), value: "0" },
                                { label: t("Read"), value: String(read) },
                                ...(grant.access === write
                                  ? [
                                      {
                                        label: t("Read and write"),
                                        value: String(write),
                                      },
                                    ]
                                  : []),
                              ]}
                              onChange={(e) =>
                                choosePermission(
                                  grant.permission,
                                  e.currentTarget.value,
                                )
                              }
                            />
                          )}
                        </Group>
                      );
                    })}
                  </>
                )}
              {step === "review" && (
                <>
                  {mode === "pat" && (
                    <>
                      <Text fw={600} size="sm">
                        {t("Existing token permissions")}
                      </Text>
                      <Text size="sm">
                        {t(
                          "The agent uses the permissions and repositories granted by the token.",
                        )}
                      </Text>
                    </>
                  )}
                  <Divider />
                  {authenticationSwitch(computer, setComputer, busy, t)}
                </>
              )}
            </>
          )}
          {error && (
            <Alert role="alert" color="red">
              {t(error)}
            </Alert>
          )}
          <Divider />
          <Group justify="space-between">
            <Button
              variant="default"
              disabled={busy}
              onClick={() => {
                if (step === "account") close();
                else
                  setStep(
                    step === "repos" || mode === "pat"
                      ? "account"
                      : step === "permissions"
                        ? "repos"
                        : "permissions",
                  );
              }}
            >
              {step === "account" ? t("Cancel") : t("Back")}
            </Button>
            {step === "account" && mode === "pat" && (
              <Button
                disabled={!draftActor || !patId || !!pat.trim() || busy}
                onClick={() => setStep("review")}
              >
                {t("Review connection")}
              </Button>
            )}
            {step === "repos" && (
              <Button
                disabled={!selectedRepos.length || busy}
                onClick={() => setStep("permissions")}
              >
                {t("Token permissions")}
              </Button>
            )}
            {step === "permissions" && (
              <Button
                disabled={!permissions.length || busy}
                onClick={() => setStep("review")}
              >
                {t("Review connection")}
              </Button>
            )}
            {step === "review" && (
              <Button
                loading={busy}
                disabled={
                  signInPending ||
                  (mode === "pat"
                    ? !draftActor || !patId || !!pat.trim()
                    : !installation ||
                      !selectedRepos.length ||
                      !permissions.length)
                }
                onClick={save}
              >
                {t("Save GitHub connection")}
              </Button>
            )}
          </Group>
          {actor && step === "account" && (
            <Button
              variant="light"
              color="red"
              disabled={busy}
              onClick={() => setDisconnecting(true)}
            >
              {t("Disconnect")}
            </Button>
          )}
        </Stack>
      </ResponsiveDialog>
    </Stack>
  );
}
