"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import type {
  WorkSessionOwnerScope,
  WorkSessionRow,
  WorkSessionTimelineItem,
} from "@chapchoo/rpc-client/wire/computers";
import type { WorkSessionClient } from "../agentTaskClient";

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
  localMac: string;
  agentComputer: string;
  queue: Readonly<Record<string, string>>;
  plan: string;
  planState: Readonly<Record<string, string>>;
  exitCode: string;
  resumeInput: string;
  terminalReason: Readonly<Record<string, string>>;
  state: Readonly<Record<string, string>>;
};

export type WorkSessionViewProps = {
  scope: WorkSessionOwnerScope;
  client: WorkSessionClient;
  copy: WorkSessionViewCopy;
  agent: { name: string; assetKey: string; basePath?: string };
  locale: string;
  localMac?: boolean;
  onUnsupported?: () => void;
  change: unknown;
};

const timelineDecoder = new TextDecoder();

function recordCanChange(item: WorkSessionTimelineItem): boolean {
  if (
    item.instructionState === "PENDING" ||
    item.instructionState === "POSSIBLE" ||
    item.instructionState === "UNCERTAIN"
  ) {
    return true;
  }
  const status = item.fields.find((field) => field.name === "STATUS");
  // A previously stored assistant message may lack a completion marker.
  if (!status) return item.kind === "ASSISTANT";
  return ['"in_progress"', '"inProgress"', '"pending"'].includes(
    timelineDecoder.decode(status.body).trim(),
  );
}

export function useWorkSessionView({
  scope,
  client,
  copy,
  change,
}: WorkSessionViewProps) {
  const [items, setItems] = useState<WorkSessionTimelineItem[]>();
  const [current, setCurrent] = useState<WorkSessionRow>();
  const [unsupported, setUnsupported] = useState(false);
  const [before, setBefore] = useState<bigint>();
  const history = useRef<WorkSessionTimelineItem[] | undefined>(undefined);
  const reads = useRef(Promise.resolve());
  const refreshing = useRef(false);
  const refreshRequested = useRef(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const [readFailure, setReadFailure] = useState<{ cursor?: bigint }>();
  const [busy, setBusy] = useState(false);
  const [resend, setResend] = useState<WorkSessionTimelineItem>();
  const resendRequests = useRef(new Map<string, string>());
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
        if (
          cursor == null &&
          !response.session &&
          !response.items.length &&
          response.nextBefore == null
        ) {
          if (active.current) setUnsupported(true);
          return;
        }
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
        let olderWindowFailed = false;
        if (cursor == null && previous) {
          const recentFirst = [...previous].reverse();
          const latestPlan = recentFirst.find(
            (item) =>
              item.kind === "PLAN" &&
              item.fields.some((field) => field.name === "TOOL_OUTPUT"),
          );
          for (const item of recentFirst) {
            if (!active.current) return;
            if (
              !refreshed.has(item.ordinal) &&
              (item === latestPlan || recordCanChange(item))
            ) {
              try {
                merge(
                  await client.history({
                    scope,
                    before: item.ordinal + 1n,
                    limit: 24,
                  }),
                );
              } catch {
                // Keep the latest page and the older record's last complete body.
                olderWindowFailed = true;
                break;
              }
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
        setReadFailure((failure) => {
          if (olderWindowFailed) return failure ?? {};
          return failure?.cursor === cursor ? undefined : failure;
        });
        if (cursor != null || previous == null) setBefore(response.nextBefore);
      });
      reads.current = read.catch(() => undefined);
      return read;
    },
    [client, scope],
  );
  const refresh = useCallback(async () => {
    refreshRequested.current = true;
    if (refreshing.current) return;
    refreshing.current = true;
    try {
      while (active.current && refreshRequested.current) {
        refreshRequested.current = false;
        await load().catch(() => {
          if (active.current) setReadFailure({});
        });
      }
    } finally {
      refreshing.current = false;
    }
  }, [load]);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  useEffect(() => {
    void refresh();
  }, [refresh, change]);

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
      void refresh();
    } catch {
      if (active.current) setError(copy.sendError);
    } finally {
      if (active.current) setBusy(false);
    }
  }

  async function stop() {
    if (busy || !current?.canStop) return;
    setError("");
    setBusy(true);
    try {
      await client.stop({ scope, generation: current.generation });
      void refresh();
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
      void refresh();
    } catch {
      if (active.current) setError(copy.sendError);
    } finally {
      if (active.current) setBusy(false);
    }
  }

  function reload(cursor?: bigint) {
    if (cursor == null) {
      void refresh();
      return;
    }
    void load(cursor).catch(() => {
      if (active.current) setReadFailure({ cursor });
    });
  }

  function confirmResend(item: WorkSessionTimelineItem) {
    setError("");
    setResend(item);
  }

  return {
    copy,
    items,
    current,
    unsupported,
    before,
    message,
    error,
    readFailure,
    busy,
    resend,
    setMessage,
    setResend,
    reload,
    confirmResend,
    send,
    stop,
    resendInstruction,
  };
}
