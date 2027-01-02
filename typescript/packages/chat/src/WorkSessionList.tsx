"use client";

import { useEffect, useState } from "react";
import { Group, Stack, Text, UnstyledButton } from "@mantine/core";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import type {
  WorkSessionList as WorkSessionResult,
  WorkSessionRow,
} from "@chapchoo/rpc-client/wire/computers";
import type { WorkSessionClient } from "./agentTaskClient";
import { affects, useChanges } from "./changes";
import { workSessionCopy } from "./workSessionCopy";
import classes from "./WorkSessionView.module.css";

type Props = {
  agentId: string;
  taskId: string;
  locale: string;
  client: WorkSessionClient;
  openSession: (session: WorkSessionRow) => void;
};

export function WorkSessionList({
  agentId,
  taskId,
  locale,
  client,
  openSession,
}: Props) {
  const [result, setResult] = useState<WorkSessionResult>();
  const [revision, setRevision] = useState(0);
  const changes = useChanges();
  const copy = workSessionCopy(locale);
  useEffect(() => {
    return changes?.observe((change) => {
      if (affects(change, agentId)) setRevision((value) => value + 1);
    });
  }, [agentId, changes]);
  useEffect(() => {
    let current = true;
    void client
      .list({ agentId, taskId })
      .then((result) => {
        if (current) setResult(result);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [agentId, client, revision, taskId]);
  if (!result?.sessions.length) return null;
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
      {result.sessions.map((session) => (
        <UnstyledButton
          key={session.sessionId}
          className={classes.sessionRow}
          onClick={() => openSession(session)}
        >
          <Group wrap="nowrap">
            <NavigationIcon name="monitor" />
            <Stack gap={3} className={classes.rowLabel}>
              <Text fw={600}>{session.title}</Text>
              <Text size="xs" c="dimmed">
                Codex ·{" "}
                {session.awaitingApproval
                  ? copy.approval
                  : states[session.state]}
                {session.replaces ? " · " + copy.replacement : ""}
              </Text>
            </Stack>
            <NavigationIcon name="forward" size="sm" />
          </Group>
        </UnstyledButton>
      ))}
      {result.coordination.length > 0 && (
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
