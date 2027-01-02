"use client";
import { RetryNotice } from "@chapchoo/ui/Feedback";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import { floatingSurfaceClassName } from "@chapchoo/ui/FloatingSurface";
import { modalGlassBackdrop } from "@chapchoo/ui/ModalGlass";
import {
  pressSurfaceClassName,
  pressTargetClassName,
  pressTriggerClassName,
} from "@chapchoo/ui/PressFeedback";
import { Sheet, SheetViewport } from "@chapchoo/ui/Sheet";
import {
  ActionIcon,
  Alert,
  Button,
  Group,
  Loader,
  Menu,
  ScrollArea,
  Text,
} from "@mantine/core";
import { useLayoutEffect, useRef, useState } from "react";
import { WorkSessionApprovals } from "../WorkSessionApprovals";
import { AgentTasks, taskCopy } from "../AgentTasks";
import { ChatPresence } from "../ChatPresence";
import { OlderRecordsContainer } from "../containers/OlderRecordsContainer";
import { useActivityIndicatorSize } from "../containers/useActivityIndicatorSize";
import { activityStatus, nativeStatus, requestErrorLabel } from "../copy";
import { MessageEditor } from "../MessageEditor";
import { notificationCopy } from "../notificationCopy";
import { ReturnToLatest } from "../ReturnToLatest";
import { ActivitySettings } from "./ActivitySettings";
import classes from "./Chat.module.css";
import { ComposerFilePicker, ComposerFiles } from "./ChatFiles";
import { ConversationBody, ConversationContent } from "./ConversationBody";
import { GitHubResultDetails } from "./ToolRecordDetails";
import { RecentConversationRecord } from "./ConversationRecord";
import { ModelSelectionEntry } from "./ModelSelection";
import { OutgoingIcon } from "./OutgoingIcon";
import { SelectionPopup } from "./SelectionPopup";
import { ThinkingIndicator } from "./ThinkingIndicator";
import { WorkSummary } from "./WorkSummary";
import { workSessionCopy } from "../workSessionCopy";
import type { WorkSessionRow } from "@chapchoo/rpc-client/wire/computers";
import type { ChatProps, ChatSettingsPage, VoiceFailure } from "../types";
import type { ReactElement, ReactNode, Ref } from "react";

const composerActionSize = "2.75rem";
const paths = {
  offline:
    "M2 2l20 20M2 9a16 16 0 0 1 4-2M11 5a16 16 0 0 1 11 4M5 13a11 11 0 0 1 5-2M16 11l3 2M9 17a5 5 0 0 1 6 0M12 20h.01",
  waveform: "M3 10v4m4.5-8v12M12 3v18m4.5-14v10m4.5-7v4",
  quietWaveform: "M3 12h.01m4.5 0h.01m4.5 0h.01m4.5 0h.01m4.5 0h.01",
  microphone:
    "M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0V5Zm-4 5v1a7 7 0 0 0 14 0v-1m-7 8v4m-3 0h6",
  microphoneOff:
    "m3 3 18 18M15 11V5a3 3 0 0 0-5.8-1M9 9v2a3 3 0 0 0 5 2M5 10v1a7 7 0 0 0 12 5m2-4v-2m-7 8v4m-3 0h6",
  close: "m6 6 12 12M18 6 6 18",
  plus: "M12 5v14M5 12h14",
  arrow: "M12 19V5m-6 6 6-6 6 6",
  menu: "M4 6h16M4 12h16M4 18h16",
  chevron: "m9 5 7 7-7 7",
  chevronLeft: "m15 5-7 7 7 7",
  chat: "M20 11a8 8 0 0 1-8 8H4l1-5a8 8 0 1 1 15-3Z",
  activity: "M3 12h4l3-7 4 14 3-7h4",
  error: "M12 8v4m0 4h.01M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z",
  check: "m5 12 4 4L19 6",
  more: "M5 12h.01M12 12h.01M19 12h.01",
  stop: "M6 6h12v12H6Z",
  sun: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M12 2v2m0 16v2M2 12h2m16 0h2",
};
export function ChatIcon({ name }: { name: keyof typeof paths }): ReactElement {
  return (
    <svg
      width="1.25rem"
      height="1.25rem"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={paths[name]} />
    </svg>
  );
}

function ChatActivityIndicator({
  error,
  activityLabel,
  agentName,
  buttonRef,
  children,
  loadingLabel,
  onOpen,
  status,
  statusLoading,
  statusWorking,
  working,
}: Pick<ChatProps, "onOpen" | "status" | "statusLoading" | "statusWorking"> & {
  error: boolean;
  activityLabel: string;
  agentName: string;
  buttonRef: Ref<HTMLButtonElement>;
  children?: ReactNode;
  loadingLabel: string;
  working: boolean;
}): ReactElement {
  const { content, size } = useActivityIndicatorSize();
  return (
    <div
      className={`${classes.bubble} ${floatingSurfaceClassName} ${pressTargetClassName}`}
      data-activity-indicator
      data-pulsing={statusWorking}
      data-error={error || void 0}
      style={
        size && {
          width: `calc(${size.width}px + 0.125rem)`,
          height: `calc(${size.height}px + 0.125rem)`,
        }
      }
    >
      <div ref={content} className={classes.bubbleBody}>
        <button
          className={`${classes.status} ${pressTriggerClassName}`}
          ref={buttonRef}
          onClick={onOpen}
          aria-haspopup="dialog"
          aria-label={`${agentName}${status ? ` · ${status}` : ""} · ${activityLabel}`}
        >
          <span className={classes.statusLine} data-error={error || void 0}>
            {status && !statusLoading ? (
              <ChatIcon
                name={error ? "error" : working ? "activity" : "chat"}
              />
            ) : null}
            <strong>{agentName}</strong>
            {status ? <span>{status}</span> : null}
            {statusLoading ? (
              <Loader size="xs" aria-label={loadingLabel} />
            ) : null}
          </span>
        </button>
        {children}
      </div>
    </div>
  );
}

function ActivitySheet({
  children,
  closeLabel,
  inactive,
  onClose,
  onExitTransitionEnd,
  opened,
  title,
}: Pick<ChatProps, "onClose" | "opened"> & {
  children: ReactNode;
  closeLabel: string;
  inactive: boolean;
  onExitTransitionEnd: () => void;
  title: ReactNode;
}): ReactElement {
  return (
    <Sheet
      opened={opened}
      returnFocus={false}
      onExitTransitionEnd={onExitTransitionEnd}
      closeOnEscape={!inactive}
      closeOnClickOutside={!inactive}
      trapFocus={!inactive}
      inactive={inactive}
      onClose={onClose}
      size="min(78dvh, 46rem)"
      title={title}
      closeButtonProps={{ "aria-label": closeLabel, disabled: inactive }}
      overlayProps={{
        ...modalGlassBackdrop,
        visible: opened && !inactive,
      }}
    >
      {children}
    </Sheet>
  );
}

function VoiceFeedback({
  error,
  copy,
  voice,
  dismiss,
}: {
  error: VoiceFailure;
  copy: ChatProps["copy"];
  voice: NonNullable<ChatProps["voice"]>;
  dismiss: () => void;
}): ReactElement {
  const message = copy.voice.errors[error];
  const retryable = error !== "authentication" && error !== "unsupported";
  const icon =
    error === "connection" || error === "interrupted"
      ? "offline"
      : error === "microphone" ||
          error === "microphoneMissing" ||
          error === "microphoneUnavailable"
        ? "microphoneOff"
        : "error";
  return (
    <div className={classes.voiceAnchor}>
      <div className={classes.voiceFeedback} role="alert">
        <span className={classes.voiceIcon}>
          <ChatIcon name={icon} />
        </span>
        <div className={classes.voiceMessage}>
          <strong>{message.title}</strong>
          <span>
            {error === "microphone"
              ? (voice.microphonePermissionHelp ?? message.help)
              : message.help}
          </span>
        </div>
        {retryable && voice.canStart !== false && (
          <Button
            variant="subtle"
            size="xs"
            className={classes.voiceRetry}
            onClick={voice.start}
          >
            {copy.voice.retry}
          </Button>
        )}
        <ActionIcon
          variant="subtle"
          size="2.125rem"
          aria-label={copy.close}
          className={classes.voiceClose}
          onClick={dismiss}
        >
          <ChatIcon name="close" />
        </ActionIcon>
      </div>
    </div>
  );
}

export function Chat(props: ChatProps): ReactElement {
  const notice = notificationCopy(props.locale);
  const { basePath, copy: c, floating: f, agent } = props;
  const voice = props.voice;
  const inCall = Boolean(voice && voice.phase !== "idle");
  const endButton = useRef<HTMLButtonElement>(null);
  const voiceError = voice?.error;
  const dismissVoiceError = (): void => {
    voice?.dismissError();
    f.editorRef.current?.focus({ preventScroll: true });
  };
  const previousCall = useRef(false);
  useLayoutEffect(() => {
    if (inCall) endButton.current?.focus({ preventScroll: true });
    else if (previousCall.current)
      f.editorRef.current?.focus({ preventScroll: true });
    previousCall.current = inCall;
  }, [inCall, f.editorRef]);
  const selection = props.modelSelection;
  const picker = selection?.editing ? selection : null;
  const pickerOpen = picker !== null;
  const nestedOpen = pickerOpen || props.nestedActivityOpen === true;
  const modelButton = useRef<HTMLButtonElement>(null);
  const permissionButton = useRef<HTMLButtonElement>(null);
  const pickerAction = useRef<HTMLButtonElement>(null);
  const settingsPages = props.settingsPages;
  const settingsPage = settingsPages.page;
  const sheet = props.taskSheet;
  const taskPage = sheet?.route.page;
  const taskDetail = taskPage === "detail";
  const taskId = sheet?.route.page === "detail" ? sheet.route.id : undefined;
  const [selectedWork, selectWork] = useState<{
    taskId: string;
    session: WorkSessionRow;
  }>();
  const workSession =
    selectedWork?.taskId === taskId ? selectedWork?.session : undefined;
  const showTaskList =
    taskPage === "list" ||
    (sheet?.route.page === "detail" && sheet.route.from === "list");
  const detail = settingsPage ? settingsPages[settingsPage] : null;
  const taskTitle = workSession
    ? workSessionCopy(props.locale).session
    : taskDetail
      ? taskCopy(props.locale).detail
      : showTaskList
        ? taskCopy(props.locale).tasks
        : undefined;
  const showOverview = !detail && !taskTitle;
  const taskReturnFocus = useRef<HTMLElement | null>(null);
  function selectTaskRoute(
    route: Parameters<NonNullable<ChatProps["taskSheet"]>["navigate"]>[0],
  ): void {
    if (
      route.page !== "preview" &&
      document.activeElement instanceof HTMLElement
    ) {
      taskReturnFocus.current = document.activeElement;
    }
    selectWork(undefined);
    sheet?.navigate(route);
  }
  const goBack = (): void => {
    if (settingsPage) settingsPages.onPageChange(null);
    else if (workSession) selectWork(undefined);
    else if (sheet)
      sheet.navigate({
        page: sheet.route.page === "detail" ? sheet.route.from : "preview",
      });
  };
  const detailBack = useRef<HTMLButtonElement>(null);
  const supplyLink = useRef<HTMLButtonElement>(null);
  const promptLink = useRef<HTMLButtonElement>(null);
  const activityViewport = useRef<HTMLDivElement>(null);
  const settingsTarget = useRef<HTMLDivElement>(null);
  const opensAtSettings = useRef(false);
  useLayoutEffect(() => {
    if (props.opened && opensAtSettings.current && settingsTarget.current) {
      opensAtSettings.current = false;
      settingsTarget.current.scrollIntoView({ block: "start" });
    }
  });
  const returnTo = useRef<{ page: ChatSettingsPage; scroll: number } | null>(
    null,
  );
  const enterSettings = (page: ChatSettingsPage): void => {
    returnTo.current = {
      page,
      scroll: activityViewport.current?.scrollTop ?? 0,
    };
    settingsPages.onPageChange(page);
  };
  useLayoutEffect(() => {
    if (!props.opened) {
      return;
    }
    const taskOrigin = taskReturnFocus.current;
    if (
      !settingsPage &&
      taskPage !== "detail" &&
      taskOrigin?.isConnected &&
      taskOrigin.getClientRects().length > 0
    ) {
      taskOrigin.focus({ preventScroll: true });
      taskReturnFocus.current = null;
    } else if (settingsPage || (taskPage && taskPage !== "preview")) {
      detailBack.current?.focus({ preventScroll: true });
    } else if (returnTo.current) {
      const { page, scroll } = returnTo.current;
      if (activityViewport.current) {
        activityViewport.current.scrollTop = scroll;
      }
      const row = page === "supply" ? supplyLink.current : promptLink.current;
      row?.focus({ preventScroll: true });
      returnTo.current = null;
    }
  }, [props.opened, settingsPage, taskPage]);
  const wasPickerOpen = useRef<"model" | "permission" | null>(null);
  const pickerKind = picker?.editKind;
  useLayoutEffect(() => {
    if (pickerOpen) {
      modelButton.current?.removeAttribute("data-autofocus");
      permissionButton.current?.removeAttribute("data-autofocus");
    }
    if (props.opened) {
      if (pickerOpen && !wasPickerOpen.current) {
        pickerAction.current?.focus();
      } else if (!pickerOpen && wasPickerOpen.current) {
        const opener = (
          wasPickerOpen.current === "permission"
            ? permissionButton
            : modelButton
        ).current;
        // When the parent focus trap reactivates, start at the retained row.
        opener?.setAttribute("data-autofocus", "");
        opener?.focus({ preventScroll: true });
      }
    }
    wasPickerOpen.current = props.opened ? (pickerKind ?? null) : null;
  }, [props.opened, pickerOpen, pickerKind]);
  const working = props.stoppable && props.activity === "working";
  const records = props.recentRecords.records;
  const currentPlan = props.conversation.region.latestPlan;
  const startup = props.conversation.region.header.startup;
  const failedToOpen =
    props.conversation.read === "ready" &&
    startup?.type === "failed" &&
    startup.reason === "sourceUnavailable" &&
    Boolean(props.conversation.region.header.native);
  const motionSource = `${agent.id}:${props.conversation.region.header.conversationId}:${props.conversation.region.header.source?.snapshotId ?? ""}`;
  const messagesFailed =
    props.messages.read === "error" || props.messages.olderRead === "error";
  const activityFailed =
    props.conversation.read === "error" ||
    props.conversation.olderRead === "error";
  const refreshIssue = messagesFailed
    ? c.error
    : activityFailed
      ? c.activityRefreshError
      : undefined;
  const indicatorStatus =
    props.activityError?.title ?? refreshIssue ?? props.status;
  return (
    <>
      <AgentTheme palette={agent.paletteKey}>
        <main className={classes.workspace} aria-label={agent.name}>
          <header className={classes.presenceHeader}>
            <div className={classes.left}>{props.windowControls}</div>
            <div className={classes.presence} ref={f.profileRef}>
              <button
                type="button"
                className={`${classes.portrait} ${floatingSurfaceClassName} ${pressSurfaceClassName}`}
                onClick={props.onOpen}
                aria-haspopup="dialog"
                aria-label={`${c.activity}: ${agent.name}`}
              >
                <CharacterArtwork
                  basePath={basePath}
                  assetKey={agent.profileImage.assetKey}
                  className={classes.artwork}
                />
              </button>
              <ChatActivityIndicator
                error={Boolean(props.activityError)}
                activityLabel={c.activity}
                agentName={agent.name}
                buttonRef={props.focus.statusRef}
                loadingLabel={c.loading}
                onOpen={props.onOpen}
                status={indicatorStatus}
                statusLoading={
                  !props.activityError &&
                  (Boolean(refreshIssue) || props.statusLoading)
                }
                statusWorking={props.statusWorking}
                working={working}
              >
                {props.statusAction}
              </ChatActivityIndicator>
              {props.statusFeedback}
              {indicatorStatus ? (
                <span className={classes.srOnly} role="status">
                  {indicatorStatus}
                </span>
              ) : null}
            </div>
            <div className={classes.right}>
              {props.headerControls}
              {props.notifications ? (
                <Menu shadow="md" position="bottom-end">
                  <Menu.Target>
                    <ActionIcon
                      variant="subtle"
                      size="2.75rem"
                      aria-label={notice.menu}
                      className={classes.more}
                    >
                      <ChatIcon name="more" />
                    </ActionIcon>
                  </Menu.Target>
                  <Menu.Dropdown>
                    <Menu.Item component="a" {...props.detailLink}>
                      {c.detail}
                    </Menu.Item>
                    <Menu.Item
                      onClick={() => {
                        opensAtSettings.current = true;
                        props.onOpen();
                      }}
                    >
                      {notice.settings}
                    </Menu.Item>
                    <Menu.Item onClick={props.onOpen}>{c.activity}</Menu.Item>
                    <Menu.Divider />
                    <Menu.Item
                      disabled={props.notifications.busy}
                      onClick={props.notifications.toggle}
                    >
                      {props.notifications.muted ? notice.unmute : notice.mute}
                    </Menu.Item>
                  </Menu.Dropdown>
                </Menu>
              ) : (
                <ActionIcon
                  onClick={props.onOpen}
                  variant="subtle"
                  size="2.75rem"
                  aria-haspopup="dialog"
                  aria-label={c.activity}
                  className={classes.more}
                >
                  <ChatIcon name="more" />
                </ActionIcon>
              )}
            </div>
          </header>
          {failedToOpen ? (
            <Alert
              className={classes.windowNotice}
              color="red"
              role="alert"
              title={activityStatus(c, "sourceUnavailable")}
            >
              {c.sourceUnavailableDetail}
            </Alert>
          ) : null}
          {props.modelSelection?.recovery ? (
            <Alert
              className={classes.windowNotice}
              color="yellow"
              role="status"
            >
              <Group justify="space-between">
                <Text size="sm">
                  {props.modelSelection.copy.beforeStart.replace(
                    "{model}",
                    props.modelSelection.recovery.label,
                  )}
                </Text>
                <Button
                  variant="default"
                  onClick={() => {
                    props.modelSelection?.recover();
                    props.onOpen();
                  }}
                >
                  {props.modelSelection.copy.change}
                </Button>
              </Group>
            </Alert>
          ) : null}
          <div className={classes.timelineShell} ref={f.shellRef}>
            <ScrollArea
              className={classes.scrollRoot}
              viewportRef={f.viewportRef}
              type="hover"
              overscrollBehavior="auto"
              onPointerDown={(event) => {
                if (event.nativeEvent.isTrusted)
                  props.notifications?.interact();
              }}
              classNames={{
                viewport: classes.viewport,
                scrollbar: classes.scrollbar,
                content: classes.scrollContent,
              }}
              viewportProps={{
                role: "log",
                "aria-label": c.message,
                tabIndex: 0,
                onTouchMove: (event) => {
                  if (event.nativeEvent.isTrusted)
                    props.notifications?.interact();
                },
                onKeyDown: (event) => {
                  if (event.nativeEvent.isTrusted)
                    props.notifications?.interact();
                },
                onWheel: (event) => {
                  if (event.nativeEvent.isTrusted)
                    props.notifications?.interact();
                },
              }}
            >
              <div className={classes.conversation} ref={f.contentRef}>
                <OlderRecordsContainer
                  controls={props.messages}
                  viewportRef={f.viewportRef}
                  contentRef={f.contentRef}
                  followingLatest={!f.detached}
                />
                <OlderRecordsContainer
                  controls={{
                    ...props.conversation,
                    region: {
                      ...props.conversation.region,
                      older: void 0,
                    },
                  }}
                  viewportRef={f.viewportRef}
                  contentRef={f.contentRef}
                  followingLatest={!f.detached}
                />
                <ChatPresence key={`empty:${motionSource}`}>
                  {props.messages.read === "ready" &&
                  props.conversation.region.header.state !== "loading" &&
                  props.messages.region.messages.length === 0 &&
                  props.conversation.region.records.length === 0 &&
                  !props.conversation.submissions?.length &&
                  !props.conversation.region.inputs?.length ? (
                    <div key="empty" className={classes.empty}>
                      <CharacterArtwork
                        basePath={basePath}
                        assetKey={agent.profileImage.assetKey}
                        className={classes.emptyPortrait}
                      />
                      <h1>{agent.name}</h1>
                      <p>{c.empty}</p>
                    </div>
                  ) : null}
                </ChatPresence>
                <ConversationBody
                  controls={props.conversation}
                  messages={props.messages}
                  unreadMarker={props.notifications?.marker}
                  unreadLabel={notice.readBoundary}
                  copy={c}
                  writable={props.writable}
                  nativeWritable={props.nativeWritable}
                  agentName={agent.name}
                  attachmentAccess={props.attachmentAccess}
                  agentProfile={{
                    basePath,
                    assetKey: agent.profileImage.assetKey,
                  }}
                />
                {sheet?.client.work && (
                  <WorkSessionApprovals
                    key={agent.id}
                    client={sheet.client.work}
                    agentId={agent.id}
                    locale={props.locale}
                    notification={props.workApprovalNotification}
                  />
                )}
                <ChatPresence key={`thinking:${motionSource}`}>
                  {props.thinking ? (
                    <ThinkingIndicator key="thinking" label={c.thinking} />
                  ) : null}
                </ChatPresence>
              </div>
            </ScrollArea>
            <footer
              className={classes.composerArea}
              ref={f.overlayRef}
              onInput={(event) => {
                if (event.nativeEvent.isTrusted)
                  props.notifications?.interact();
              }}
              onKeyDown={(event) => {
                if (
                  voiceError &&
                  event.key === "Escape" &&
                  !event.defaultPrevented &&
                  !event.nativeEvent.isComposing
                ) {
                  event.stopPropagation();
                  dismissVoiceError();
                }
              }}
            >
              {voice && voiceError && (
                <VoiceFeedback
                  error={voiceError}
                  copy={c}
                  voice={voice}
                  dismiss={dismissVoiceError}
                />
              )}
              <ReturnToLatest
                key={`return:${motionSource}`}
                visible={f.detached && !voiceError}
                unread={f.unseen || Boolean(props.notifications?.count)}
                label={c.scrollDown}
                unreadLabel={
                  props.notifications?.count
                    ? notice.count(props.notifications.count)
                    : c.newMessages
                }
                onLatest={() => {
                  props.notifications?.jump();
                  props.messages.onLatest();
                }}
              />
              <ChatPresence key={`composer:${motionSource}`}>
                {props.inputError ? (
                  <div
                    key="input-error"
                    id="chat-input-error"
                    role="alert"
                    className={classes.composerError}
                  >
                    <OutgoingIcon kind="error" />
                    <span>{props.inputError}</span>
                  </div>
                ) : null}
              </ChatPresence>
              <WorkSummary
                key={agent.id}
                work={props.conversation.region.header.work}
                copy={c.workSummary}
              />
              <div
                className={classes.composer}
                data-error={Boolean(props.inputError) || void 0}
              >
                {voice && voice.phase !== "idle" ? (
                  <div className={classes.voiceControls}>
                    <span className={classes.voiceSignal}>
                      {voice.phase === "connecting" ? (
                        <Loader size="1.25rem" color="currentColor" />
                      ) : (
                        <ChatIcon
                          name={
                            voice.phase === "listening"
                              ? "waveform"
                              : "quietWaveform"
                          }
                        />
                      )}
                    </span>
                    <div className={classes.voiceStatus}>
                      <Text component="span" role="status" size="sm" fw={600}>
                        {c.voice[voice.phase]}
                      </Text>
                      {voice.elapsed && (
                        <span
                          className={classes.voiceDuration}
                          aria-hidden="true"
                        >
                          {voice.elapsed}
                        </span>
                      )}
                    </div>
                    {voice.phase !== "connecting" && (
                      <ActionIcon
                        size="2.75rem"
                        radius="xl"
                        variant="default"
                        className={classes.voiceMute}
                        data-muted={voice.phase !== "listening" || void 0}
                        aria-label={
                          voice.phase === "listening"
                            ? c.voice.mute
                            : c.voice.resume
                        }
                        disabled={voice.phase === "resuming"}
                        onClick={voice.toggleMute}
                      >
                        <ChatIcon
                          name={
                            voice.phase === "listening"
                              ? "microphone"
                              : "microphoneOff"
                          }
                        />
                      </ActionIcon>
                    )}
                    <ActionIcon
                      ref={endButton}
                      size="2.75rem"
                      radius="xl"
                      className={classes.voiceEnd}
                      aria-label={c.voice.end}
                      onClick={voice.end}
                    >
                      <ChatIcon name="close" />
                    </ActionIcon>
                  </div>
                ) : (
                  <>
                    <MessageEditor
                      id={f.inputId}
                      editorRef={f.editorRef}
                      value={props.input}
                      writable
                      pending={false}
                      label={c.message}
                      error={Boolean(props.inputError)}
                      placeholder={`${agent.name} · ${c.input}`}
                      onChange={props.onInput}
                      onPasteFiles={(files) => {
                        if (props.files.selecting && props.files.openPicker()) {
                          props.files.add(files);
                        }
                      }}
                      onSend={props.onSend}
                    />
                    <ComposerFiles
                      files={props.files}
                      locale={props.locale}
                      focusComposer={() =>
                        f.editorRef.current?.focus({ preventScroll: true })
                      }
                    />
                    <div className={classes.composerActions}>
                      <ComposerFilePicker
                        files={props.files}
                        locale={props.locale}
                      />
                      <div className={classes.composerRight}>
                        <span>{c.codex}</span>
                        {voice && voice.canStart !== false ? (
                          <ActionIcon
                            variant="filled"
                            className={classes.voiceStart}
                            size={composerActionSize}
                            aria-label={c.voice.start}
                            onClick={voice.start}
                          >
                            <ChatIcon name="waveform" />
                          </ActionIcon>
                        ) : (
                          <ActionIcon
                            variant="filled"
                            className={classes.send}
                            size={composerActionSize}
                            aria-label={c.send}
                            disabled={!props.sendable}
                            onPointerDown={(event) => event.preventDefault()}
                            onClick={(event) => {
                              if (event.nativeEvent.isTrusted)
                                props.notifications?.interact();
                              f.editorRef.current?.focus({
                                preventScroll: true,
                              });
                              props.onSend();
                            }}
                          >
                            <ChatIcon name="arrow" />
                          </ActionIcon>
                        )}
                      </div>
                    </div>
                  </>
                )}
              </div>
            </footer>
          </div>
        </main>
      </AgentTheme>
      {props.navigationOverlay}
      <AgentTheme palette={agent.paletteKey}>
        <ActivitySheet
          opened={props.opened}
          // Restore focus to the Chat Activity Indicator on return to the transcript.
          onExitTransitionEnd={(): void => {
            selectWork(undefined);
            returnTo.current = null;
            if (props.historyOpened) {
              return;
            }
            props.focus.activityClosed();
          }}
          inactive={nestedOpen}
          onClose={props.onClose}
          title={
            detail || taskTitle ? (
              <Group component="span" gap="sm" wrap="nowrap">
                <ActionIcon
                  ref={detailBack}
                  type="button"
                  variant="subtle"
                  size="2.75rem"
                  aria-label={settingsPages.backLabel}
                  onClick={goBack}
                >
                  <ChatIcon name="chevronLeft" />
                </ActionIcon>
                <span>{detail?.title ?? taskTitle}</span>
              </Group>
            ) : (
              c.activity
            )
          }
          closeLabel={c.close}
        >
          {detail && (
            <SheetViewport key={settingsPage} className={classes.panelBody}>
              <div className={classes.activityScroll}>{detail.content}</div>
            </SheetViewport>
          )}
          {sheet && props.opened && showTaskList && (
            <SheetViewport
              className={classes.panelBody}
              style={taskDetail ? { display: "none" } : undefined}
            >
              <div className={classes.activityScroll}>
                <AgentTasks
                  sheet={{
                    ...sheet,
                    route: { page: "list" },
                    navigate: selectTaskRoute,
                  }}
                  agentId={agent.id}
                  workSessionAgent={{
                    name: agent.name,
                    assetKey: agent.profileImage.assetKey,
                    basePath,
                  }}
                  locale={props.locale}
                />
              </div>
            </SheetViewport>
          )}
          {sheet && props.opened && taskDetail && (
            <SheetViewport key="task-detail" className={classes.panelBody}>
              <div className={classes.activityScroll}>
                <AgentTasks
                  sheet={sheet}
                  workSession={workSession}
                  openWorkSession={(session) => {
                    if (taskId) selectWork({ taskId, session });
                  }}
                  agentId={agent.id}
                  workSessionAgent={{
                    name: agent.name,
                    assetKey: agent.profileImage.assetKey,
                    basePath,
                  }}
                  locale={props.locale}
                />
              </div>
            </SheetViewport>
          )}
          <SheetViewport
            style={showOverview ? undefined : { display: "none" }}
            key="activity"
            ref={activityViewport}
            className={classes.panelBody}
          >
            <div
              className={classes.activityScroll}
              role="region"
              aria-label={c.activity}
            >
              <a
                className={`${classes.detailIdentity} ${pressSurfaceClassName}`}
                {...props.detailLink}
              >
                <CharacterArtwork
                  basePath={basePath}
                  assetKey={agent.profileImage.assetKey}
                  className={classes.detailPortrait}
                />
                <span className={classes.detailIdentityText}>
                  <strong>{agent.name}</strong>
                  <span>{c.detail}</span>
                </span>
                <ChatIcon name="chevron" />
              </a>
              {sheet && props.opened && (
                <AgentTasks
                  sheet={{
                    ...sheet,
                    route: { page: "preview" },
                    navigate: selectTaskRoute,
                  }}
                  agentId={agent.id}
                  workSessionAgent={{
                    name: agent.name,
                    assetKey: agent.profileImage.assetKey,
                    basePath,
                  }}
                  locale={props.locale}
                />
              )}
              {props.activityNotice}
              {refreshIssue ? (
                <RetryNotice
                  message={refreshIssue}
                  retryLabel={c.retry}
                  onRetry={() => {
                    if (messagesFailed) props.messages.onRead();
                    if (activityFailed) props.conversation.onRead();
                  }}
                />
              ) : null}
              {props.activityError ? (
                <section
                  className={classes.activityError}
                  aria-labelledby="chat-activity-error-title"
                >
                  <ChatIcon name="error" />
                  <div>
                    <h2 id="chat-activity-error-title">
                      {props.activityError.title}
                    </h2>
                    <p>{props.activityError.description}</p>
                  </div>
                </section>
              ) : null}
              {props.activityControls}
              <div ref={settingsTarget}>
                <ActivitySettings
                  label={c.settings}
                  model={
                    selection ? (
                      <ModelSelectionEntry
                        controls={selection}
                        buttonRef={modelButton}
                      />
                    ) : null
                  }
                  permission={
                    selection &&
                    (selection.permissionChoices.length > 0 ||
                      selection.readFailed) ? (
                      <ModelSelectionEntry
                        controls={selection}
                        kind="permission"
                        buttonRef={permissionButton}
                      />
                    ) : null
                  }
                  supply={
                    <Button
                      ref={supplyLink}
                      variant="default"
                      fullWidth
                      onClick={() => enterSettings("supply")}
                    >
                      {settingsPages.supply.title}
                    </Button>
                  }
                  prompt={
                    <Button
                      ref={promptLink}
                      variant="default"
                      fullWidth
                      onClick={() => enterSettings("prompt")}
                    >
                      {settingsPages.prompt.title}
                    </Button>
                  }
                />
              </div>
              <div className={classes.summary}>
                <span>
                  {agent.name} · {c.codex}
                </span>
                <h2>{c.execution}</h2>
                {!props.activityError && props.status ? (
                  <p>{props.status}</p>
                ) : null}
                {props.activity === "authenticationRequired" ? (
                  <Button component="a" {...props.detailLink} variant="default">
                    {c.authenticationSettings}
                  </Button>
                ) : null}
                {props.conversation.stopError ? (
                  <Text size="sm" c="red" role="alert">
                    {requestErrorLabel(c, props.conversation.stopError)}
                  </Text>
                ) : props.conversation.stop !== "idle" ? (
                  <p
                    role={
                      props.conversation.stop === "rejected"
                        ? "alert"
                        : "status"
                    }
                  >
                    {props.conversation.stop === "rejected"
                      ? c.stopRejected
                      : c[props.conversation.stop]}
                  </p>
                ) : null}
                {props.conversation.region.header.workId ? (
                  <Button
                    variant="default"
                    onClick={props.onStop}
                    disabled={
                      !props.stoppable ||
                      props.stopDisabled ||
                      props.conversation.stop !== "idle"
                    }
                    leftSection={<ChatIcon name="stop" />}
                  >
                    {c.stop}
                  </Button>
                ) : null}
              </div>
              {currentPlan ? (
                <div className={classes.taskHeading}>
                  <h3>{c.plan}</h3>
                </div>
              ) : null}
              {currentPlan?.plan?.type === "items" ? (
                <ol className={classes.tasks}>
                  {currentPlan.plan.items.map((item, index) => (
                    <li key={index}>
                      <span>
                        {item.content} · {nativeStatus(c, item.status)}
                      </span>
                    </li>
                  ))}
                </ol>
              ) : currentPlan?.plan?.type === "text" ? (
                <ConversationContent
                  parts={[{ type: "text", text: currentPlan.plan.text }]}
                />
              ) : currentPlan ? (
                <ConversationContent parts={currentPlan.content} />
              ) : null}
              <section className={classes.tools}>
                <Button
                  variant="subtle"
                  fullWidth
                  rightSection={<ChatIcon name="chevron" />}
                  onClick={() => props.conversation.onHistory()}
                  classNames={{ inner: classes.historyLinkInner }}
                >
                  {c.history}
                </Button>
                <div
                  className={
                    records.length > 5 || props.recentRecords.older
                      ? classes.recentFade
                      : void 0
                  }
                >
                  {props.recentRead === "error" ? (
                    <RetryNotice
                      message={c.recordsError}
                      retryLabel={c.retry}
                      onRetry={props.onReadRecent}
                    />
                  ) : props.recentRead === "loading" ? (
                    <Text role="status" size="sm" c="dimmed">
                      {c.loading}
                    </Text>
                  ) : null}
                  {records.slice(-5).map((record) => (
                    <div key={record.key}>
                      <RecentConversationRecord
                        record={record}
                        copy={c}
                        onOpen={() => props.conversation.onHistory(record)}
                      />
                      {record.toolOutput &&
                      record.description === "GitHub comment" ? (
                        <GitHubResultDetails json={record.toolOutput.json} />
                      ) : null}
                    </div>
                  ))}
                </div>
              </section>
            </div>
          </SheetViewport>
        </ActivitySheet>
        {picker && props.opened ? (
          <SelectionPopup
            controls={picker}
            closeLabel={c.close}
            actionRef={pickerAction}
          />
        ) : null}
        <Sheet
          opened={props.historyOpened}
          onClose={props.onCloseHistory}
          title={c.history}
          closeButtonProps={{ "aria-label": c.close }}
          size="100dvh"
          returnFocus={false}
          overlayProps={modalGlassBackdrop}
        >
          {props.historyContent}
        </Sheet>
        {props.activityOverlay}
      </AgentTheme>
    </>
  );
}
