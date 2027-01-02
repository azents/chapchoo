"use client";

import { useEffect, useRef, useState } from "react";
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
  const oldestSession = useRef<string | undefined>(undefined);
  const reload = useRef<() => void>(() => undefined);
  const [failed, setFailed] = useState(false);
  const [failedPage, setFailedPage] = useState<"sessions" | "coordination">();
  const [paging, setPaging] = useState(false);
  const changes = useChanges();
  const copy = workSessionCopy(locale);
  useEffect(() => {
    oldestSession.current = result?.sessions.at(-1)?.sessionId;
  }, [result]);
  useEffect(() => {
    let current = true;
    let reading = false;
    let refreshPending = false;

    async function readRange() {
      const result = await client.list({ agentId, taskId });
      const sessions = [...result.sessions];
      const sessionIds = new Set(sessions.map((item) => item.sessionId));
      const cursors = new Set<string>();
      let nextSessionsBefore = result.nextSessionsBefore;
      while (
        current &&
        nextSessionsBefore &&
        oldestSession.current &&
        !sessionIds.has(oldestSession.current)
      ) {
        if (cursors.has(nextSessionsBefore)) {
          throw new Error("Work sessions cursor did not advance");
        }
        cursors.add(nextSessionsBefore);
        const page = await client.list({
          agentId,
          taskId,
          sessionsBefore: nextSessionsBefore,
        });
        for (const session of page.sessions) {
          if (sessionIds.has(session.sessionId)) continue;
          sessionIds.add(session.sessionId);
          sessions.push(session);
        }
        nextSessionsBefore = page.nextSessionsBefore;
      }
      if (!current) return;
      setResult((previous) => {
        if (!previous || result.limit === 0) return result;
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
    }

    async function refresh() {
      refreshPending = true;
      if (reading) return;
      reading = true;
      try {
        while (current && refreshPending) {
          refreshPending = false;
          try {
            await readRange();
          } catch {
            if (current) setFailed(true);
          }
        }
      } finally {
        reading = false;
      }
    }

    reload.current = () => void refresh();
    void refresh();
    const unsubscribe = changes?.observe((change) => {
      if (affects(change, agentId)) void refresh();
    });
    return () => {
      current = false;
      reload.current = () => undefined;
      unsubscribe?.();
    };
  }, [agentId, changes, client, taskId]);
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
      else reload.current();
    },
    paging,
    loadMore,
  };
}
