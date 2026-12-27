import { AgentTasks } from "@chapchoo/chat/AgentTasks";
import { agentTaskClient } from "@chapchoo/chat/agentTaskClient";
import { GitHubTools } from "@chapchoo/chat/GitHubTools";
import { ComputerControls } from "@chapchoo/chat/components/ComputerControls";
import { SystemPrompt } from "@chapchoo/chat/components/SystemPrompt";
import {
  ProfileImageChoices,
  ProfilePaletteChoices,
} from "@chapchoo/chat/components/ProfileChoices";
import classes from "@chapchoo/chat/components/ProfilePresentation.module.css";
import {
  AgentProfileHeader,
  ProfilePreview,
} from "@chapchoo/chat/components/ProfilePreview";
import { WorkspaceLocation } from "./Workspace";
import { computerDetailCopy } from "@chapchoo/chat/computerDetailCopy";
import { useSystemPromptEditor } from "@chapchoo/chat/containers/useSystemPromptEditor";
import { profileStyle } from "@chapchoo/chat/profilePalette";
import { systemPromptCopy } from "@chapchoo/chat/systemPromptCopy";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { ConfirmationDialog } from "@chapchoo/ui/ConfirmationDialog";
import { LoadingFeedback } from "@chapchoo/ui/Feedback";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import { agentPaletteKeys } from "@chapchoo/web-core/agent-profile";
import { computerCopy } from "@chapchoo/web-core/computer-messages";
import {
  Alert,
  Box,
  Button,
  Group,
  Modal,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { useEffect, useMemo, useRef, useState } from "react";
import { githubClient } from "@chapchoo/web-core/github-tools";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { invokeClient } from "./clientProtocol";
import { connectionErrorKind } from "./clientConnections";
import { useRemoteComputer } from "./useRemoteComputer";
import type { ClientScope } from "./clientProtocol";
import type { Agent, AgentOperations, Profile, ProfileDraft } from "./desktop";
import type { ReactElement } from "react";
import type { TaskChatFocus } from "@chapchoo/chat/AgentTasks";

interface AgentDetailsProps {
  agent: Agent;
  operations: AgentOperations;
  scope?: ClientScope;
  formatError: (failure: unknown) => string;
  onOpenChat: (context?: TaskChatFocus) => void;
  onSaved: (agent: Agent) => void;
}

export function AgentDetails({
  agent,
  operations,
  scope,
  formatError,
  onOpenChat,
  onSaved,
}: AgentDetailsProps): ReactElement {
  const github = useMemo(
    () =>
      githubClient(async (operation, payload) => {
        const args = { operation, payload: Array.from(payload) };
        const result = scope
          ? await invokeClient<number[]>(scope, "desktop_github_call", args)
          : await invoke<number[]>("desktop_local_github_call", args);
        return Uint8Array.from(result);
      }),
    [scope],
  );
  const tasks = useMemo(
    () =>
      agentTaskClient(async (operation, payload) => {
        const args = { operation, payload: Array.from(payload) };
        const data = scope
          ? await invokeClient<number[]>(scope, "desktop_task_call", args)
          : await invoke<number[]>("desktop_local_task_call", args);
        return Uint8Array.from(data);
      }),
    [scope],
  );
  const [tasksOpen, setTasksOpen] = useState(false);
  const [taskUpdates, setTaskUpdates] = useState(0);
  useEffect(() => {
    if (!tasksOpen || scope) return;
    let current = true;
    const listener = listen("local-agent-change", () => {
      if (current) setTaskUpdates((value) => value + 1);
    });
    return (): void => {
      current = false;
      void listener.then((stop) => stop()).catch(() => undefined);
    };
  }, [scope, tasksOpen]);
  const [task, setTask] = useState<string>();
  const [draft, setDraft] = useState<ProfileDraft | null>(null);
  const editBase = useRef(agent);
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [saving, setSaving] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string>();
  const [computerDetails, setComputerDetails] = useState(false);
  const prompt = useSystemPromptEditor({
    agentId: agent.id,
    mobile: false,
    unavailable: false,
    copy: systemPromptCopy(navigator.language),
    read: () => operations.getSystemPrompt(agent),
    async write(content) {
      await operations.saveSystemPrompt(agent, content);
    },
  });
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return (): void => {
      mounted.current = false;
    };
  }, []);
  const isMounted = (): boolean => mounted.current;
  const remote = useRemoteComputer(scope);
  const computer = remote.computer;
  const confirmation = remote.actions.confirmation;
  const locale = navigator.language;
  const powerCopy = computerCopy(locale);

  function edit(): void {
    editBase.current = agent;
    setDraft({
      name: agent.name,
      imageId: agent.imageId,
      paletteKey: agent.paletteKey,
    });
    setError(undefined);
    if (profiles.length || loading) return;
    setLoading(true);
    void operations
      .profiles()
      .then((images) => {
        if (mounted.current) setProfiles(images);
      })
      .catch((failure: unknown) => {
        if (mounted.current) setError(formatError(failure));
      })
      .finally(() => {
        if (mounted.current) setLoading(false);
      });
  }

  function save(): void {
    if (!draft?.name.trim() || saving) return;
    setSaving(true);
    setError(undefined);
    void operations
      .updateProfile(editBase.current, { ...draft, name: draft.name.trim() })
      .then((updated) => {
        if (!mounted.current) return;
        onSaved(updated);
        setDraft(null);
      })
      .catch(async (failure: unknown) => {
        if (!mounted.current) return;
        setError(formatError(failure));
        if (connectionErrorKind(failure) === "conflict") {
          const latest = await operations.agents().catch(() => []);
          const refreshed = latest.find((current) => current.id === agent.id);
          if (isMounted() && refreshed) {
            const previous = editBase.current;
            editBase.current = refreshed;
            setDraft(
              (current) =>
                current && {
                  name:
                    current.name === previous.name
                      ? refreshed.name
                      : current.name,
                  imageId:
                    current.imageId === previous.imageId
                      ? refreshed.imageId
                      : current.imageId,
                  paletteKey:
                    current.paletteKey === previous.paletteKey
                      ? refreshed.paletteKey
                      : current.paletteKey,
                },
            );
            onSaved(refreshed);
            setError(
              "The profile changed. Review your draft before saving again.",
            );
          }
        }
      })
      .finally(() => {
        if (mounted.current) setSaving(false);
      });
  }

  const savedImage = {
    id: agent.imageId,
    assetKey: agent.imageAssetKey,
    internalName: "Current image",
  };
  const images = profiles.map((image) => ({
    ...image,
    internalName: image.name,
  }));
  if (!images.some((image) => image.id === savedImage.id)) {
    images.unshift({ ...savedImage, name: savedImage.internalName });
  }
  const selectedImage =
    images.find((image) => image.id === draft?.imageId) ?? savedImage;

  return (
    <AgentTheme palette={agent.paletteKey}>
      <Stack className={classes.content} gap="xl" mx="auto" w="100%">
        <Button
          variant="subtle"
          onClick={() => onOpenChat()}
          leftSection={<NavigationIcon name="back" size="sm" />}
          style={{ alignSelf: "start" }}
        >
          Chat
        </Button>
        <AgentProfileHeader
          basePath=""
          assetKey={agent.imageAssetKey}
          paletteKey={agent.paletteKey}
          name={agent.name}
          handle={agent.handle}
          editLabel="Edit profile"
          onEdit={edit}
        />
        <Button
          variant="default"
          style={{ alignSelf: "start" }}
          onClick={() => setTasksOpen(true)}
        >
          {locale.startsWith("ko") ? "작업" : "Tasks"}
        </Button>
        <Modal
          opened={tasksOpen}
          title={agent.name}
          closeButtonProps={{
            "aria-label": locale.startsWith("ko") ? "닫기" : "Close",
          }}
          onClose={() => {
            setTasksOpen(false);
            setTask(undefined);
          }}
          size="xl"
          centered
        >
          {tasksOpen && (
            <AgentTasks
              agentId={agent.id}
              locale={locale}
              timeZone={Intl.DateTimeFormat().resolvedOptions().timeZone}
              client={tasks}
              selected={task}
              update={taskUpdates}
              select={setTask}
              formatError={formatError}
              rejected={(error) =>
                [
                  "conflict",
                  "invalid_input",
                  "not_found",
                  "access_denied",
                ].includes(connectionErrorKind(error))
              }
              openChat={onOpenChat}
              openAgentChat={() => onOpenChat()}
            />
          )}
        </Modal>
        <SystemPrompt {...prompt} />
        <GitHubTools
          key={agent.id}
          agentId={agent.id}
          teamId={scope?.workspaceId}
          client={github}
          openExternal={(url) => invoke<void>("chat_open_external", { url })}
        />
        {agent.authenticationName && (
          <Group justify="space-between" className={classes.authenticationRow}>
            <Text fw={600}>Model connection</Text>
            <Text size="sm" c="dimmed">
              {agent.authenticationName}
            </Text>
          </Group>
        )}
        {scope ? (
          computer ? (
            <ComputerControls
              computer={computer}
              copy={powerCopy}
              detailCopy={computerDetailCopy(locale)}
              stale={remote.stale}
              pending={remote.pending}
              detailsOpened={computerDetails}
              onOpenDetails={() => setComputerDetails(true)}
              onCloseDetails={() => setComputerDetails(false)}
              onAction={(action) =>
                remote.actions.select(action, computer.requestId)
              }
              onRefresh={remote.refresh}
              formatTime={(value) =>
                new Intl.DateTimeFormat(locale, {
                  dateStyle: "medium",
                  timeStyle: "short",
                }).format(value)
              }
            />
          ) : remote.failure ? (
            <Button variant="subtle" onClick={remote.refresh}>
              {powerCopy.retryRead}
            </Button>
          ) : (
            <LoadingFeedback message={powerCopy.refreshing} />
          )
        ) : (
          <Group gap="xs">
            <NavigationIcon name="monitor" />
            <Text>This Mac</Text>
          </Group>
        )}
        <WorkspaceLocation
          handle={agent.handle}
          agent={agent.id}
          account={scope?.account}
        />
        {remote.failure && !confirmation && (
          <Alert color="red" role="alert">
            {remote.failure}
          </Alert>
        )}
        <ConfirmationDialog
          opened={confirmation !== null}
          title={
            confirmation ? powerCopy[confirmation.action] : powerCopy.confirm
          }
          message={
            confirmation?.action === "retryPreparation"
              ? powerCopy.retryPreparationWarning
              : powerCopy.stopWarning
          }
          confirmLabel={powerCopy.confirm}
          cancelLabel={powerCopy.cancel}
          onConfirm={remote.actions.confirm}
          onCancel={remote.actions.cancel}
          state={
            remote.pending
              ? { type: "PENDING" }
              : remote.failure
                ? { type: "ERROR", message: remote.failure }
                : { type: "READY" }
          }
        />
        <Modal
          opened={draft !== null}
          title="Edit profile"
          size="50rem"
          centered
          onClose={() => {
            if (!saving) setDraft(null);
          }}
          closeOnEscape={!saving}
          closeOnClickOutside={!saving}
          classNames={{
            header: classes.editorHeader,
            title: classes.editorTitle,
          }}
        >
          {draft && (
            <Box
              component="form"
              style={profileStyle(draft.paletteKey)}
              onSubmit={(event) => {
                event.preventDefault();
                save();
              }}
            >
              <Box className={classes.editorGrid}>
                <Box className={classes.editorPreview}>
                  <ProfilePreview
                    basePath=""
                    assetKey={selectedImage.assetKey}
                    name={draft.name || "Agent name"}
                    paletteKey={draft.paletteKey}
                    handle={agent.handle}
                    label="Preview"
                    caption="Preview"
                  />
                </Box>
                <Stack gap="xl">
                  <ProfileImageChoices
                    basePath=""
                    label="Profile image"
                    images={images}
                    selected={draft.imageId}
                    disabled={saving || loading}
                    onChange={(imageId) => setDraft({ ...draft, imageId })}
                  />
                  <TextInput
                    label="Name"
                    value={draft.name}
                    maxLength={120}
                    required
                    withAsterisk={false}
                    disabled={saving}
                    onChange={(event) =>
                      setDraft({ ...draft, name: event.currentTarget.value })
                    }
                  />
                  <ProfilePaletteChoices
                    copy={paletteCopy}
                    selected={draft.paletteKey}
                    disabled={saving}
                    onChange={(paletteKey) =>
                      setDraft({ ...draft, paletteKey })
                    }
                    onRandom={() => {
                      const choices = agentPaletteKeys.filter(
                        (key) => key !== draft.paletteKey,
                      );
                      const paletteKey =
                        choices[Math.floor(Math.random() * choices.length)];
                      if (paletteKey) setDraft({ ...draft, paletteKey });
                    }}
                  />
                  <Box className={classes.handleNote}>
                    <Text size="xs">@{agent.handle}</Text>
                    <Text size="xs" c="dimmed">
                      The handle stays the same.
                    </Text>
                  </Box>
                </Stack>
              </Box>
              {error && (
                <Alert color="red" role="alert" mt="lg">
                  {error}
                </Alert>
              )}
              <Group justify="flex-end" className={classes.editorFooter}>
                <Button
                  type="button"
                  variant="default"
                  disabled={saving}
                  onClick={() => setDraft(null)}
                >
                  Cancel
                </Button>
                <Button
                  type="submit"
                  className={classes.primary}
                  loading={saving}
                  disabled={!draft.name.trim()}
                >
                  Save profile
                </Button>
              </Group>
            </Box>
          )}
        </Modal>
      </Stack>
    </AgentTheme>
  );
}

const paletteCopy = {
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
