"use client";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import { ConfirmationDialog } from "@chapchoo/ui/ConfirmationDialog";
import { ContextSidebar } from "@chapchoo/ui/ContextSidebar";
import { floatingSurfaceClassName } from "@chapchoo/ui/FloatingSurface";
import { modalGlassBackdrop } from "@chapchoo/ui/ModalGlass";
import { PageFailure } from "@chapchoo/ui/PageFailure";
import {
  pressSurfaceClassName,
  pressTargetClassName,
  pressTriggerClassName,
} from "@chapchoo/ui/PressFeedback";
import { Sheet, SheetViewport } from "@chapchoo/ui/Sheet";
import { agentPath } from "@chapchoo/web-core/workspace";
import {
  ActionIcon,
  Alert,
  Button,
  Drawer,
  Group,
  Loader,
  ScrollArea,
  Text,
} from "@mantine/core";
import { useLayoutEffect, useRef } from "react";
import { ComputerControls } from "../../components/ComputerControls";
import { profileStyle } from "../../profilePalette";
import { ChatPresence } from "../ChatPresence";
import { OlderRecordsContainer } from "../containers/OlderRecordsContainer";
import { useActivityIndicatorSize } from "../containers/useActivityIndicatorSize";
import { activityStatus, nativeStatus, requestErrorLabel } from "../copy";
import { MessageEditor } from "../MessageEditor";
import { ReturnToLatest } from "../ReturnToLatest";
import { ActivitySettings } from "./ActivitySettings";
import classes from "./Chat.module.css";
import { ComposerFilePicker, ComposerFiles } from "./ChatFiles";
import { ConversationBody, ConversationContent } from "./ConversationBody";
import { RecentConversationRecord } from "./ConversationRecord";
import { ModelSelectionEntry } from "./ModelSelection";
import { OutgoingIcon } from "./OutgoingIcon";
import { SelectionPopup } from "./SelectionPopup";
import { ThinkingIndicator } from "./ThinkingIndicator";
import { WorkSummary } from "./WorkSummary";
import type { ChatProps, ChatSettingsPage } from "../types";
import type { ReactElement, ReactNode, Ref } from "react";

const paths = {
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
function Icon({ name }: { name: keyof typeof paths }): ReactElement {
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

function Navigation(props: ChatProps): ReactElement {
  return (
    <ContextSidebar
      label={props.navigation?.label ?? props.product.copy.agents}
      header={props.navigation?.selector ?? props.navigation?.header}
      content={props.agentNavigation}
      items={props.navigation?.items ?? []}
      onSelect={props.onCloseNav}
    />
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
              <Icon name={error ? "error" : working ? "activity" : "chat"} />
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

export function Chat(props: ChatProps): ReactElement {
  const { product: p, copy: c, floating: f, agent } = props;
  const attachmentConversation =
    props.messages.region.conversationId ??
    props.conversation.region.header.conversationId;
  const selection = props.modelSelection;
  const picker = selection?.editing ? selection : null;
  const pickerOpen = picker !== null;
  const nestedOpen = pickerOpen || Boolean(p.confirmation) || p.detailsOpened;
  const modelButton = useRef<HTMLButtonElement>(null);
  const permissionButton = useRef<HTMLButtonElement>(null);
  const pickerAction = useRef<HTMLButtonElement>(null);
  const settingsPages = props.settingsPages;
  const settingsPage = settingsPages.page;
  const detail = settingsPage ? settingsPages[settingsPage] : null;
  const detailBack = useRef<HTMLButtonElement>(null);
  const supplyLink = useRef<HTMLButtonElement>(null);
  const promptLink = useRef<HTMLButtonElement>(null);
  const activityViewport = useRef<HTMLDivElement>(null);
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
    if (settingsPage) {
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
  }, [props.opened, settingsPage]);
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
  if (p.access !== "authorized") {
    return (
      <PageFailure
        title={p.copy.agents}
        message={
          p.access === "signedOut" ? c.signInRequired : c.identityReadError
        }
        appearance={p.appearance}
        retryLabel={p.access === "signedOut" ? p.copy.signIn : p.copy.retryRead}
        onRetry={p.onRefresh}
      />
    );
  }
  const detailHref = agentPath(p.basePath, p.data.teamHandle, agent.handle);
  const start = agent.computer.actions.find((item) => item.action === "start");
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
  const indicatorStatus = props.activityError?.title ?? props.status;
  return (
    <div className={classes.frame}>
      <aside
        className={classes.sidebar}
        data-collapsed={props.desktopNavCollapsed || void 0}
        inert={props.desktopNavCollapsed}
        aria-hidden={props.desktopNavCollapsed || void 0}
        id="chat-sidebar"
      >
        <div className={classes.sidebarInner}>
          {!props.navOpened ? <Navigation {...props} /> : null}
        </div>
      </aside>
      <AgentTheme palette={agent.paletteKey}>
        <main
          className={classes.workspace}
          style={profileStyle(agent.paletteKey)}
          aria-label={agent.name}
        >
          <header className={classes.presenceHeader}>
            <div className={classes.left}>
              <ActionIcon
                variant="subtle"
                size="2.75rem"
                className={`${floatingSurfaceClassName} ${classes.mobileNavigation}`}
                aria-label={c.menu}
                ref={props.focus.navigationRef}
                onClick={props.onOpenNav}
              >
                <Icon name="menu" />
              </ActionIcon>
              <ActionIcon
                variant="subtle"
                size="2.75rem"
                className={`${floatingSurfaceClassName} ${classes.desktopNavigation}`}
                ref={props.focus.desktopNavigationRef}
                aria-controls="chat-sidebar"
                aria-expanded={!props.desktopNavCollapsed}
                aria-label={
                  props.desktopNavCollapsed
                    ? c.expandSidebar
                    : c.collapseSidebar
                }
                onClick={props.onToggleDesktopNav}
              >
                <Icon
                  name={props.desktopNavCollapsed ? "menu" : "chevronLeft"}
                />
              </ActionIcon>
            </div>
            <div className={classes.presence} ref={f.profileRef}>
              <button
                type="button"
                className={`${classes.portrait} ${floatingSurfaceClassName} ${pressSurfaceClassName}`}
                onClick={props.onOpen}
                aria-haspopup="dialog"
                aria-label={`${c.activity}: ${agent.name}`}
              >
                <CharacterArtwork
                  basePath={p.basePath}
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
                statusLoading={!props.activityError && props.statusLoading}
                statusWorking={props.statusWorking}
                working={working}
              >
                {agent.computer.power === "stopped" ? (
                  <button
                    className={`${classes.power} ${pressSurfaceClassName}`}
                    disabled={p.stale || p.pending || !start?.available}
                    onClick={() => p.onAction("start")}
                  >
                    {p.copy.start}
                  </button>
                ) : null}
              </ChatActivityIndicator>
              {agent.computer.power === "stopped" &&
              p.failedAction === "start" &&
              !p.confirmation ? (
                <span className={classes.startRequestError} role="alert">
                  {c.computerStartRequestError}
                  {p.error ? ` · ${p.error}` : null}
                </span>
              ) : null}
              {indicatorStatus ? (
                <span className={classes.srOnly} role="status">
                  {indicatorStatus}
                </span>
              ) : null}
            </div>
            <div className={classes.right}>
              {props.accountControls}
              <ActionIcon
                onClick={props.onOpen}
                variant="subtle"
                size="2.75rem"
                aria-haspopup="dialog"
                aria-label={c.activity}
                className={classes.more}
              >
                <Icon name="more" />
              </ActionIcon>
            </div>
          </header>
          {failedToOpen ? (
            <Alert
              color="red"
              role="alert"
              title={activityStatus(c, "sourceUnavailable")}
            >
              {c.sourceUnavailableDetail}
            </Alert>
          ) : null}
          {props.modelSelection?.recovery ? (
            <Alert color="yellow" role="status">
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
              classNames={{
                viewport: classes.viewport,
                scrollbar: classes.scrollbar,
                content: classes.scrollContent,
              }}
              viewportProps={{
                role: "log",
                "aria-label": c.message,
                tabIndex: 0,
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
                  !props.conversation.region.inputs?.length ? (
                    <div key="empty" className={classes.empty}>
                      <CharacterArtwork
                        basePath={p.basePath}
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
                  copy={c}
                  writable={props.writable}
                  nativeWritable={props.nativeWritable}
                  agentName={agent.name}
                  attachmentAccess={
                    attachmentConversation
                      ? {
                          basePath: p.basePath,
                          agentId: agent.id,
                          conversationId: attachmentConversation,
                          power:
                            !p.stale &&
                            agent.computer.intent === "running" &&
                            agent.computer.phase === "starting"
                              ? "starting"
                              : agent.computer.power === "stopped"
                                ? "stopped"
                                : agent.computer.power === "running" &&
                                    agent.computer.connector === "connected" &&
                                    !p.stale
                                  ? "running"
                                  : "unavailable",
                          start:
                            !p.stale && !p.pending && start?.available
                              ? () => p.onAction("start")
                              : void 0,
                        }
                      : void 0
                  }
                  agentProfile={{
                    basePath: p.basePath,
                    assetKey: agent.profileImage.assetKey,
                  }}
                />
                <ChatPresence key={`thinking:${motionSource}`}>
                  {props.thinking ? (
                    <ThinkingIndicator key="thinking" label={c.thinking} />
                  ) : null}
                </ChatPresence>
              </div>
            </ScrollArea>
            <footer className={classes.composerArea} ref={f.overlayRef}>
              <ReturnToLatest
                key={`return:${motionSource}`}
                visible={f.detached}
                unread={f.unseen}
                label={c.scrollDown}
                unreadLabel={c.newMessages}
                onLatest={props.messages.onLatest}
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
                <MessageEditor
                  id={f.inputId}
                  editorRef={f.editorRef}
                  value={props.input}
                  writable
                  pending={props.enqueuePending}
                  label={c.message}
                  error={Boolean(props.inputError)}
                  placeholder={`${agent.name} · ${c.input}`}
                  onChange={props.onInput}
                  onSend={props.onSend}
                />
                <ComposerFiles
                  files={props.files}
                  focusComposer={() =>
                    f.editorRef.current?.focus({ preventScroll: true })
                  }
                />
                <div className={classes.composerActions}>
                  <ComposerFilePicker files={props.files} />
                  <div className={classes.composerRight}>
                    <span>{c.codex}</span>
                    <ActionIcon
                      variant="filled"
                      className={classes.send}
                      size="2.25rem"
                      aria-label={c.send}
                      disabled={!props.sendable}
                      onPointerDown={(event) => event.preventDefault()}
                      onClick={() => {
                        f.editorRef.current?.focus({ preventScroll: true });
                        props.onSend();
                      }}
                    >
                      <Icon name="arrow" />
                    </ActionIcon>
                  </div>
                </div>
              </div>
            </footer>
          </div>
        </main>
      </AgentTheme>
      <Drawer
        opened={props.navOpened}
        returnFocus={false}
        onExitTransitionEnd={props.focus.navigationClosed}
        closeOnEscape={!props.secondaryOverlay}
        closeOnClickOutside={!props.secondaryOverlay}
        trapFocus={!props.secondaryOverlay}
        onClose={props.onCloseNav}
        position="left"
        size="18.125rem"
        title={props.navigation?.label ?? c.menu}
        closeButtonProps={{ "aria-label": c.close, size: "2.75rem" }}
      >
        <Navigation {...props} />
      </Drawer>
      <AgentTheme palette={agent.paletteKey}>
        <ActivitySheet
          opened={props.opened}
          // Restore focus to the Chat Activity Indicator on return to the transcript.
          onExitTransitionEnd={(): void => {
            returnTo.current = null;
            if (props.historyOpened) {
              return;
            }
            props.focus.activityClosed();
          }}
          inactive={nestedOpen}
          onClose={props.onClose}
          title={
            detail ? (
              <Group component="span" gap="sm" wrap="nowrap">
                <ActionIcon
                  ref={detailBack}
                  type="button"
                  variant="subtle"
                  size="2.75rem"
                  aria-label={settingsPages.backLabel}
                  onClick={() => settingsPages.onPageChange(null)}
                >
                  <Icon name="chevronLeft" />
                </ActionIcon>
                <span>{detail.title}</span>
              </Group>
            ) : (
              c.activity
            )
          }
          closeLabel={c.close}
        >
          {detail ? (
            <SheetViewport key={settingsPage} className={classes.panelBody}>
              <div className={classes.activityScroll}>{detail.content}</div>
            </SheetViewport>
          ) : (
            <SheetViewport
              key="activity"
              ref={activityViewport}
              className={classes.panelBody}
            >
              <div
                className={classes.activityScroll}
                role="region"
                aria-label={c.activity}
                style={profileStyle(agent.paletteKey)}
              >
                <a
                  className={`${classes.detailIdentity} ${pressSurfaceClassName}`}
                  href={detailHref}
                >
                  <CharacterArtwork
                    basePath={p.basePath}
                    assetKey={agent.profileImage.assetKey}
                    className={classes.detailPortrait}
                  />
                  <span className={classes.detailIdentityText}>
                    <strong>{agent.name}</strong>
                    <span>{c.detail}</span>
                  </span>
                  <Icon name="chevron" />
                </a>
                {p.stale ? (
                  <Alert color="yellow" mb="lg">
                    {p.copy.stale}
                  </Alert>
                ) : null}
                {p.error && p.failedAction && !p.confirmation ? (
                  <Alert color="red" mb="lg">
                    {p.failedAction === "force"
                      ? p.copy.force
                      : p.copy[p.failedAction]}
                    {": "}
                    {p.error}
                  </Alert>
                ) : null}
                {props.activityError ? (
                  <section
                    className={classes.activityError}
                    aria-labelledby="chat-activity-error-title"
                  >
                    <Icon name="error" />
                    <div>
                      <h2 id="chat-activity-error-title">
                        {props.activityError.title}
                      </h2>
                      <p>{props.activityError.description}</p>
                    </div>
                  </section>
                ) : null}
                <ComputerControls
                  {...p}
                  agent={agent}
                  onDetailsExit={props.focus.nestedClosed}
                />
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
                <div className={classes.summary}>
                  <span>
                    {agent.name} · {c.codex}
                  </span>
                  <h2>{c.execution}</h2>
                  {!props.activityError && props.status ? (
                    <p>{props.status}</p>
                  ) : null}
                  {props.activity === "authenticationRequired" ? (
                    <Button component="a" href={detailHref} variant="default">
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
                      leftSection={<Icon name="stop" />}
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
                    rightSection={<Icon name="chevron" />}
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
                      <Group role="alert" gap="xs" justify="space-between">
                        <Text size="sm" c="dimmed">
                          {c.recordsError}
                        </Text>
                        <Button
                          variant="subtle"
                          size="xs"
                          onClick={props.onReadRecent}
                        >
                          {c.retry}
                        </Button>
                      </Group>
                    ) : props.recentRead === "loading" ? (
                      <Text role="status" size="sm" c="dimmed">
                        {c.loading}
                      </Text>
                    ) : null}
                    {records.slice(-5).map((record) => (
                      <RecentConversationRecord
                        key={record.key}
                        record={record}
                        copy={c}
                        onOpen={() => props.conversation.onHistory(record)}
                      />
                    ))}
                  </div>
                </section>
              </div>
            </SheetViewport>
          )}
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
        <ConfirmationDialog
          opened={p.confirmation !== null}
          title={
            p.confirmation === "force"
              ? p.copy.force
              : p.confirmation
                ? p.copy[p.confirmation]
                : p.copy.confirm
          }
          message={
            p.confirmation === "force"
              ? p.copy.forceWarning
              : p.confirmation === "delete"
                ? p.copy.deleteWarning
                : p.confirmation === "retryPreparation"
                  ? p.copy.retryPreparationWarning
                  : p.copy.stopWarning
          }
          confirmLabel={p.copy.confirm}
          cancelLabel={p.copy.cancel}
          onConfirm={p.onConfirm}
          onCancel={p.onCancel}
          onExitTransitionEnd={props.focus.nestedClosed}
          destructive={
            p.confirmation === "delete" || p.confirmation === "force"
          }
          state={
            p.pending
              ? { type: "PENDING" }
              : p.error
                ? { type: "ERROR", message: p.error }
                : { type: "READY" }
          }
        />
      </AgentTheme>
    </div>
  );
}
