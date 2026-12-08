"use client";
import { ChatIcon, Chat as SharedChat } from "@chapchoo/chat/components/Chat";
import classes from "@chapchoo/chat/components/Chat.module.css";
import { ConfirmationDialog } from "@chapchoo/ui/ConfirmationDialog";
import { ContextSidebar } from "@chapchoo/ui/ContextSidebar";
import { floatingSurfaceClassName } from "@chapchoo/ui/FloatingSurface";
import { PageFailure } from "@chapchoo/ui/PageFailure";
import { pressSurfaceClassName } from "@chapchoo/ui/PressFeedback";
import { agentPath } from "@chapchoo/web-core/workspace";
import { ActionIcon, Alert, Drawer } from "@mantine/core";
import { useLocale } from "next-intl";
import { ComputerControls } from "../../components/ComputerControls";
import type { ChatProps } from "../types";
import type { ReactElement } from "react";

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

export function Chat(props: ChatProps): ReactElement {
  const { product: p, copy: c, agent } = props;
  const locale = useLocale();
  const attachmentConversation =
    props.messages.region.conversationId ??
    props.conversation.region.header.conversationId;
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
  const start = agent.computer.actions.find((item) => item.action === "start");
  const power =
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
          : "unavailable";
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
      <SharedChat
        {...props}
        locale={locale}
        basePath={p.basePath}
        detailLink={{
          href: agentPath(p.basePath, p.data.teamHandle, agent.handle),
        }}
        attachmentAccess={
          attachmentConversation
            ? {
                locale,
                conversationId: attachmentConversation,
                power,
                start:
                  !p.stale && !p.pending && start?.available
                    ? () => p.onAction("start")
                    : void 0,
                address: (conversationId, owner, attachmentId, kind) => {
                  const query = new URLSearchParams({
                    agentId: agent.id,
                    conversationId,
                    ...owner,
                    attachmentId,
                  });
                  return `${p.basePath}/api/chat-attachments/${kind}?${query}`;
                },
              }
            : void 0
        }
        windowControls={
          <>
            {" "}
            <ActionIcon
              variant="subtle"
              size="2.75rem"
              className={`${floatingSurfaceClassName} ${classes.mobileNavigation}`}
              aria-label={c.menu}
              ref={props.focus.navigationRef}
              onClick={props.onOpenNav}
            >
              <ChatIcon name="menu" />
            </ActionIcon>
            <ActionIcon
              variant="subtle"
              size="2.75rem"
              className={`${floatingSurfaceClassName} ${classes.desktopNavigation}`}
              ref={props.focus.desktopNavigationRef}
              aria-controls="chat-sidebar"
              aria-expanded={!props.desktopNavCollapsed}
              aria-label={
                props.desktopNavCollapsed ? c.expandSidebar : c.collapseSidebar
              }
              onClick={props.onToggleDesktopNav}
            >
              <ChatIcon
                name={props.desktopNavCollapsed ? "menu" : "chevronLeft"}
              />
            </ActionIcon>
          </>
        }
        headerControls={props.accountControls}
        statusAction={
          agent.computer.power === "stopped" ? (
            <button
              className={`${classes.power} ${pressSurfaceClassName}`}
              disabled={p.stale || p.pending || !start?.available}
              onClick={() => p.onAction("start")}
            >
              {p.copy.start}
            </button>
          ) : null
        }
        statusFeedback={
          agent.computer.power === "stopped" &&
          p.failedAction === "start" &&
          !p.confirmation ? (
            <span className={classes.startRequestError} role="alert">
              {c.computerStartRequestError}
              {p.error ? ` · ${p.error}` : null}
            </span>
          ) : null
        }
        navigationOverlay={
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
        }
        nestedActivityOpen={Boolean(p.confirmation) || p.detailsOpened}
        activityNotice={
          <>
            {" "}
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
          </>
        }
        activityControls={
          <ComputerControls
            {...p}
            agent={agent}
            onDetailsExit={props.focus.nestedClosed}
          />
        }
        activityOverlay={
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
        }
      />
    </div>
  );
}
