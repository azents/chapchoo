"use client";

import { useEffect, useState } from "react";
import type {
  WorkSessionList as WorkSessionResult,
  WorkSessionRow,
} from "@chapchoo/rpc-client/wire/computers";
import type { WorkSessionClient } from "../agentTaskClient";
import { affects, useChanges } from "../changes";
import { workSessionCopy } from "../workSessionCopy";

type Props = {
  agentId: string;
  taskId: string;
  locale: string;
  client: WorkSessionClient;
  basePath?: string;
  openSession: (session: WorkSessionRow) => void;
};

function mergeCurrent<T>(
  head: T[],
  cursor: string | undefined,
  previous: T[],
  previousCursor: string | undefined,
  id: (item: T) => string,
): [T[], string | undefined] {
  const headIds = new Set(head.map(id));
  if (!previous.some((row) => headIds.has(id(row)))) return [head, cursor];
  const retained = previous.filter((row) => !headIds.has(id(row)));
  return [[...head, ...retained], retained.length ? previousCursor : cursor];
}

export function useWorkSessionList({
  agentId,
  taskId,
  locale,
  client,
  openSession,
  basePath = "",
}: Props) {
  const [result, setResult] = useState<WorkSessionResult>();
  const [revision, setRevision] = useState(0);
  const [failed, setFailed] = useState(false);
  const [failedPage, setFailedPage] = useState<"sessions" | "coordination">();
  const [paging, setPaging] = useState(false);
  const reload = () => setRevision((value) => value + 1);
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
        if (!current) return;
        setResult((previous) => {
          if (!previous || result.limit === 0) return result;
          const [sessions, nextSessionsBefore] = mergeCurrent(
            result.sessions,
            result.nextSessionsBefore,
            previous.sessions,
            previous.nextSessionsBefore,
            (item) => item.sessionId,
          );
          const [coordination, nextCoordinationBefore] = mergeCurrent(
            result.coordination,
            result.nextCoordinationBefore,
            previous.coordination,
            previous.nextCoordinationBefore,
            (item) => item.eventId,
          );
          return {
            ...result,
            sessions,
            coordination,
            nextSessionsBefore,
            nextCoordinationBefore,
          };
        });
        setFailed(false);
      })
      .catch(() => {
        if (current) setFailed(true);
      });
    return () => {
      current = false;
    };
  }, [agentId, client, revision, taskId]);
  async function loadMore(section: "sessions" | "coordination") {
    if (!result || paging) return;
    const sessions = section === "sessions";
    const cursor = sessions
      ? result.nextSessionsBefore
      : result.nextCoordinationBefore;
    if (!cursor) return;
    setPaging(true);
    setFailedPage(undefined);
    try {
      const page = await client.list({
        agentId,
        taskId,
        sessionsBefore: sessions ? cursor : undefined,
        coordinationBefore: sessions ? undefined : cursor,
      });
      setResult((previous) => {
        if (
          !previous ||
          (sessions
            ? previous.nextSessionsBefore
            : previous.nextCoordinationBefore) !== cursor
        )
          return previous;
        return sessions
          ? {
              ...previous,
              sessions: [
                ...previous.sessions,
                ...page.sessions.filter(
                  (item) =>
                    !previous.sessions.some(
                      (row) => row.sessionId === item.sessionId,
                    ),
                ),
              ],
              nextSessionsBefore: page.nextSessionsBefore,
              sessionCount: page.sessionCount,
            }
          : {
              ...previous,
              coordination: [
                ...previous.coordination,
                ...page.coordination.filter(
                  (item) =>
                    !previous.coordination.some(
                      (row) => row.eventId === item.eventId,
                    ),
                ),
              ],
              nextCoordinationBefore: page.nextCoordinationBefore,
            };
      });
    } catch {
      setFailedPage(section);
    } finally {
      setPaging(false);
    }
  }
  return {
    result,
    copy,
    locale,
    openSession,
    basePath,
    failed: failed || failedPage != null,
    reload: () => {
      if (failedPage) void loadMore(failedPage);
      else reload();
    },
    paging,
    loadMore,
  };
}
