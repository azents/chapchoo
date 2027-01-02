"use client";

import { Button, Group, Stack, Text, UnstyledButton } from "@mantine/core";
import { RetryNotice } from "@chapchoo/ui/Feedback";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { useWorkSessionList } from "./containers/useWorkSessionList";
import classes from "./WorkSessionView.module.css";

export function WorkSessionListView({
  result,
  copy,
  locale,
  openSession,
  basePath,
  failed,
  reload,
  paging,
  loadMore,
}: ReturnType<typeof useWorkSessionList>) {
  if (!failed && !result?.sessions.length && !result?.coordination.length)
    return null;
  const labels: Readonly<Record<string, string>> = copy.report;
  const time = new Intl.DateTimeFormat(locale, {
    dateStyle: "medium",
    timeStyle: "short",
  });
  const states: Readonly<Record<string, string>> = copy.state;
  return (
    <Stack gap="xs">
      {result && result.sessions.length > 0 && (
        <Group gap="xs">
          <Text component="h3" size="md" fw={600}>
            {copy.session}
          </Text>
          <Text size="xs" c="dimmed">
            {result.sessionCount || result.sessions.length}
          </Text>
        </Group>
      )}
      {failed && (
        <RetryNotice
          message={copy.loadError}
          retryLabel={copy.reload}
          onRetry={reload}
        />
      )}
      {result?.sessions.length ? (
        <div className={classes.sessionRows}>
          {result.sessions.map((session) => (
            <UnstyledButton
              key={session.sessionId}
              className={classes.sessionRow}
              onClick={() => openSession(session)}
            >
              <Group wrap="nowrap">
                <span
                  aria-hidden="true"
                  className={classes.harnessMark}
                  style={{
                    maskImage: `url(${basePath}/design-assets/icons/codex/mark.svg)`,
                  }}
                />
                <Stack gap={3} className={classes.rowLabel}>
                  <Text fw={600}>{session.title}</Text>
                  <Text size="xs" c="dimmed">
                    Codex{session.replaces ? " · " + copy.replacement : ""}
                  </Text>
                </Stack>
                <Text size="xs" c="dimmed" className={classes.rowStatus}>
                  {session.awaitingApproval
                    ? copy.approval
                    : (session.queueReason &&
                        copy.queue[session.queueReason]) ||
                      states[session.state]}
                </Text>
                <NavigationIcon name="forward" size="sm" />
              </Group>
            </UnstyledButton>
          ))}
        </div>
      ) : null}
      {result?.nextSessionsBefore && (
        <Button
          variant="default"
          loading={paging}
          onClick={() => void loadMore("sessions")}
        >
          {copy.moreSessions}
        </Button>
      )}
      {result != null && result.coordination.length > 0 && (
        <Stack gap="xs" mt="xs">
          <Text component="h3" size="md" fw={600}>
            {copy.coordination}
          </Text>
          {result.coordination.map((event) => (
            <div key={event.eventId}>
              <Text size="sm">
                {labels[event.kind] ?? copy.coordination} · {event.sessionTitle}
              </Text>
              <Text size="xs" c="dimmed">
                {event.kind === "OWNER_INSTRUCTION"
                  ? copy.ownerToMain
                  : copy.workerToMain}{" "}
                · {time.format(Number(event.occurredAtMs))}
              </Text>
            </div>
          ))}
          {result.nextCoordinationBefore && (
            <Button
              variant="default"
              loading={paging}
              onClick={() => void loadMore("coordination")}
            >
              {copy.moreCoordination}
            </Button>
          )}
        </Stack>
      )}
    </Stack>
  );
}

export const WorkSessionList = createReactContainer(
  "WorkSessionList",
  useWorkSessionList,
  WorkSessionListView,
);
