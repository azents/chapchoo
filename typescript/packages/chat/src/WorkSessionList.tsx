"use client";

import { Group, Stack, Text, UnstyledButton } from "@mantine/core";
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
      <Text component="h3" size="md" fw={600}>
        {copy.session}
      </Text>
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
                    : states[session.state]}
                </Text>
                <NavigationIcon name="forward" size="sm" />
              </Group>
            </UnstyledButton>
          ))}
        </div>
      ) : null}
      {result != null && result.coordination.length > 0 && (
        <details className={classes.tool}>
          <summary>{copy.coordination}</summary>
          <Stack gap="xs" mt="xs">
            {result.coordination.map((event) => (
              <div key={event.eventId}>
                <Text size="sm">
                  {labels[event.kind] ?? copy.coordination} ·{" "}
                  {event.sessionTitle}
                </Text>
                <Text size="xs" c="dimmed">
                  {time.format(Number(event.occurredAtMs))}
                </Text>
              </div>
            ))}
          </Stack>
        </details>
      )}
    </Stack>
  );
}

export const WorkSessionList = createReactContainer(
  "WorkSessionList",
  useWorkSessionList,
  WorkSessionListView,
);
