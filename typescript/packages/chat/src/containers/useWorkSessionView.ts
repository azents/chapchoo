"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import type {
  WorkSessionOwnerScope,
  WorkSessionRow,
  WorkSessionTimelineItem,
} from "@chapchoo/rpc-client/wire/computers";
import type { WorkSessionClient } from "../agentTaskClient";
import { useWorkSessionFields } from "./useWorkSessionFields";

export type WorkSessionViewCopy = {
  session: string;
  assignment: string;
  owner: string;
  tool: string;
  more: string;
  loading: string;
  reload: string;
  loadError: string;
  sendError: string;
  input: string;
  send: string;
  resend: string;
  resendWarning: string;
  stop: string;
  stopAll: string;
  actions: string;
  stopError: string;
  confirmStopAll: string;
  approval: string;
  fullItem: string;
  state: Readonly<Record<string, string>>;
};

export type WorkSessionViewProps = {
  scope: WorkSessionOwnerScope;
  session: WorkSessionRow;
  client: WorkSessionClient;
  copy: WorkSessionViewCopy;
  agent: { name: string; assetKey: string; basePath?: string };
  locale: string;
  change: unknown;
};

export function useWorkSessionView({
  scope,
  session,
  client,
  copy,
  change,
}: WorkSessionViewProps) {
  const [items, setItems] = useState<WorkSessionTimelineItem[]>();
  const [current, setCurrent] = useState(session);
  const [before, setBefore] = useState<bigint>();
  const history = useRef<WorkSessionTimelineItem[] | undefined>(undefined);
  const reads = useRef(Promise.resolve());
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirmAll, setConfirmAll] = useState(false);
  const [resend, setResend] = useState<WorkSessionTimelineItem>();
  const resendRequests = useRef(new Map<string, string>());
  const allRequest = useRef<string | undefined>(undefined);
  const pending = useRef<{ id: string; text: string } | undefined>(undefined);
  const active = useRef(true);
  const load = useCallback(
    (cursor?: bigint) => {
      const read = reads.current.then(async () => {
        if (!active.current) return;
        const response = await client.history({
          scope,
          before: cursor,
          limit: 24,
        });
        const previous = history.current;
        const latest = cursor == null ? previous?.at(-1)?.ordinal : undefined;
        const byOrdinal = new Map(
          previous?.map((item) => [item.ordinal, item]),
        );
        const refreshed = new Set<bigint>();
        function merge(page: typeof response) {
          for (const item of page.items) {
            byOrdinal.set(item.ordinal, item);
            refreshed.add(item.ordinal);
          }
        }
        merge(response);
        let gap = response.nextBefore;
        while (
          active.current &&
          latest != null &&
          gap != null &&
          gap > latest + 1n
        ) {
          const page = await client.history({ scope, before: gap, limit: 24 });
          merge(page);
          if (page.nextBefore != null && page.nextBefore >= gap) {
            throw new Error("Work session timeline cursor did not advance");
          }
          gap = page.nextBefore;
        }
        if (cursor == null && previous) {
          // Reload windows containing older instructions whose delivery can still change.
          for (const item of [...previous].reverse()) {
            if (!active.current) return;
            if (
              !refreshed.has(item.ordinal) &&
              (item.instructionState === "PENDING" ||
                item.instructionState === "POSSIBLE" ||
                item.instructionState === "UNCERTAIN")
            ) {
              merge(
                await client.history({
                  scope,
                  before: item.ordinal + 1n,
                  limit: 24,
                }),
              );
            }
          }
        }
        if (!active.current) return;
        if (response.session) setCurrent(response.session);
        const merged = [...byOrdinal.values()].sort((a, b) =>
          a.ordinal < b.ordinal ? -1 : a.ordinal > b.ordinal ? 1 : 0,
        );
        history.current = merged;
        setItems(merged);
        if (cursor != null || previous == null) setBefore(response.nextBefore);
      });
      reads.current = read.catch(() => undefined);
      return read;
    },
    [client, scope],
  );
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  useEffect(() => {
    void load().catch(() => {
      if (active.current) setError(copy.loadError);
    });
  }, [load, change, copy.loadError]);

  async function send() {
    const text = message.trim();
    if (!text || busy) return;
    const draft =
      pending.current?.text === text
        ? pending.current
        : { id: crypto.randomUUID(), text };
    pending.current = draft;
    setError("");
    setBusy(true);
    try {
      await client.instruct({ scope, requestId: draft.id, text: draft.text });
      if (!active.current) return;
      pending.current = undefined;
      setMessage((previous) => (previous.trim() === text ? "" : previous));
      await load();
    } catch {
      if (active.current) setError(copy.sendError);
    } finally {
      if (active.current) setBusy(false);
    }
  }

  async function stop(all: boolean) {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      if (all) {
        if (!scope.task) return;
        allRequest.current ??= crypto.randomUUID();
        await client.stopAll({
          agentId: scope.task.agentId,
          requestId: allRequest.current,
        });
        allRequest.current = undefined;
        setConfirmAll(false);
      } else {
        await client.stop({ scope, generation: current.generation });
      }
      await load();
    } catch {
      if (active.current) setError(copy.stopError);
    } finally {
      if (active.current) setBusy(false);
    }
  }

  async function resendInstruction() {
    const original = resend?.resendInstructionId;
    const text = resend?.instructionText;
    if (!original || !text || busy) return;
    const requestId =
      resendRequests.current.get(original) ?? crypto.randomUUID();
    resendRequests.current.set(original, requestId);
    setBusy(true);
    setError("");
    try {
      await client.instruct({
        scope,
        requestId,
        text,
        replacesInstructionId: original,
      });
      resendRequests.current.delete(original);
      if (!active.current) return;
      history.current = history.current?.map((item) =>
        item.resendInstructionId === original
          ? { ...item, resendInstructionId: undefined }
          : item,
      );
      setItems(history.current);
      setResend(undefined);
      await load();
    } catch {
      if (active.current) setError(copy.sendError);
    } finally {
      if (active.current) setBusy(false);
    }
  }

  const { displayItems, expandItem } = useWorkSessionFields({
    items,
    client,
    scope,
  });

  function reload(cursor?: bigint) {
    void load(cursor)
      .then(() => {
        if (active.current) setError("");
      })
      .catch(() => {
        if (active.current) setError(copy.loadError);
      });
  }

  function confirmResend(item: WorkSessionTimelineItem) {
    setError("");
    setResend(item);
  }

  return {
    copy,
    items: displayItems,
    current,
    before,
    message,
    error,
    busy,
    confirmAll,
    resend,
    setMessage,
    setConfirmAll,
    setResend,
    reload,
    confirmResend,
    send,
    stop,
    resendInstruction,
    expandItem,
  };
}
