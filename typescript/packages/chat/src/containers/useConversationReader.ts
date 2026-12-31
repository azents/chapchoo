"use client";
import {
  mergeConversationRegion,
  settleConversationInput,
} from "@chapchoo/web-core/conversation-state";
import { useChanges, useConnected, affects } from "../changes";
import { useDocumentVisibility, useWindowEvent } from "@mantine/hooks";
import { useCallback, useEffect, useRef, useState } from "react";
import type { ConversationReadInput } from "@chapchoo/web-core/conversation-region-projection";
import type {
  ConversationAnchor,
  ConversationRegion,
  InputHistoryAnchor,
  InputReceipt,
} from "@chapchoo/web-core/conversation-types";

// Bound retained presentation if the next read never settles.
const ACTIVITY_READ_WINDOW_MS = 3_000;

export type ReadConversationRegion = (
  input: ConversationReadInput,
  surface: "activity" | "history",
) => Promise<ConversationRegion>;

export function useConversationReader(
  readRegion: ReadConversationRegion,
  initial: ConversationRegion,
  enabled: boolean,
  surface: "activity" | "history",
  stopLookup?: {
    conversationId: string;
    requestId: string;
    snapshotId: string;
  },
  initialFetch = false,
  activityAvailable = false,
  initialError = false,
  requiresNetwork = true,
): {
  region: ConversationRegion;
  read: "ready" | "loading" | "error";
  currentActivity: boolean;
  olderRead: "ready" | "loading" | "error";
  paginationReset: object;
  readingOlder: boolean;
  refresh: () => void;
  older: () => void;
  latest: () => void;
  settleInput: (
    id: string,
    conversationId: string,
    snapshotId?: string,
    accepted?: InputReceipt,
  ) => void;
} {
  const changes = useChanges();
  const connected = useConnected(changes);
  const stopRef = useRef(stopLookup);
  useEffect(() => {
    stopRef.current = stopLookup;
  }, [stopLookup]);
  const visibility = useDocumentVisibility();
  const [region, setRegion] = useState(initial);
  const [activityScope, setActivityScope] = useState({
    available: activityAvailable,
    generation: 0,
  });
  if (activityScope.available !== activityAvailable) {
    setActivityScope({
      available: activityAvailable,
      generation: activityScope.generation + 1,
    });
  }
  const [activityRead, setActivityRead] = useState<{
    generation: number;
  } | null>(initialError || initialFetch ? null : { generation: 0 });
  const activityGeneration = useRef(0);
  const invalidateActivity = useCallback(() => {
    if (surface === "activity") {
      activityGeneration.current += 1;
      setActivityRead(null);
    }
  }, [surface]);
  useEffect(() => {
    if (surface !== "activity") {
      return;
    }
    document.addEventListener("visibilitychange", invalidateActivity);
    return () =>
      document.removeEventListener("visibilitychange", invalidateActivity);
  }, [surface, invalidateActivity]);
  useEffect(() => {
    if (connected || surface !== "activity" || !activityRead) {
      return;
    }
    const deadline = window.setTimeout(() => {
      setActivityRead((current) => (current === activityRead ? null : current));
    }, ACTIVITY_READ_WINDOW_MS);
    return () => window.clearTimeout(deadline);
  }, [surface, activityRead, connected]);
  const [read, setRead] = useState<"ready" | "loading" | "error">(
    initialError
      ? "error"
      : initialFetch ||
          (surface === "history" && initial.header.state === "loading")
        ? "loading"
        : "ready",
  );
  const current = useRef(initial);
  const before = useRef<ConversationAnchor | null>(null);
  const inputBefore = useRef<InputHistoryAnchor | null>(null);
  const paged = useRef(false);
  const retryHead = useRef(false);
  const [olderRead, setOlderRead] = useState<"ready" | "loading" | "error">(
    "ready",
  );
  const [readingOlder, setReadingOlder] = useState(false);
  const [paginationReset, setPaginationReset] = useState<object>({});
  const busy = useRef(false);
  const queued = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const refresh = useRef<() => void>(() => {});
  const active = useRef(false);
  const owner = useRef(true);
  const generation = useRef(0);
  useEffect(() => {
    owner.current = true;
    return () => {
      owner.current = false;
    };
  }, []);
  useEffect(() => {
    const lifetime = ++generation.current;
    active.current = enabled && visibility === "visible";
    function hasOwner(): boolean {
      return owner.current && lifetime === generation.current;
    }
    function canRead(): boolean {
      return hasOwner() && active.current;
    }
    async function run(): Promise<void> {
      if (!canRead()) {
        return;
      }
      if (busy.current) {
        queued.current = true;
        return;
      }
      clearTimeout(timer.current ?? void 0);
      busy.current = true;
      // Failed page reads yield the next cadence to the current head. Retain
      // the page request for the following cadence instead of starving live data.
      const anchor = retryHead.current ? null : before.current;
      const inputAnchor = retryHead.current ? null : inputBefore.current;
      const snapshot = current.current.header.source?.snapshotId;
      const observed = current.current;
      const evidenceGeneration = activityGeneration.current;
      const readStarted = performance.now();
      let failed = false;
      try {
        const known = (current.current.inputs ?? []).map((item) => item.id);
        const checkInputs = known.slice(0, 25);
        const input = {
          agentId: initial.header.agentId,
          inputBefore: inputAnchor
            ? {
                acceptedAt: inputAnchor.acceptedAt,
                requestId: inputAnchor.requestId,
              }
            : void 0,
          knownInputs: (current.current.inputs ?? [])
            .filter(
              (input) =>
                !inputAnchor ||
                input.acceptedAt < inputAnchor.acceptedAt ||
                (input.acceptedAt === inputAnchor.acceptedAt &&
                  input.requestId < inputAnchor.requestId),
            )
            .slice(-24)
            .filter((input) => input.text !== void 0)
            .map((input) => input.id),
          expectedSnapshotId: snapshot,
          expectedConversationId: current.current.header.conversationId,
          checkInputs,
          stop: stopRef.current,
        };
        const request =
          surface === "activity"
            ? input
            : {
                ...input,
                before: anchor ?? undefined,
                known: current.current.records
                  .filter(
                    (record) =>
                      !anchor ||
                      record.anchor.ordinal < anchor.ordinal ||
                      (record.anchor.ordinal === anchor.ordinal &&
                        record.anchor.index < anchor.index),
                  )
                  .slice(-24)
                  .map(({ key, updatedOrdinal }) => ({ key, updatedOrdinal })),
              };
        const incoming = await readRegion(request, surface);
        // Drain the finite set retained when this read started. A hint during
        // the sweep queues a new pass without moving this pass's frontier.
        for (let index = 25; index < known.length; index += 25) {
          if (
            !hasOwner() ||
            observed !== current.current ||
            incoming.header.conversationId !== observed.header.conversationId ||
            incoming.header.source?.snapshotId !== snapshot
          )
            break;
          const page = await readRegion(
            { ...request, checkInputs: known.slice(index, index + 25) },
            surface,
          );
          if (
            page.header.conversationId !== incoming.header.conversationId ||
            page.header.source?.snapshotId !== snapshot
          ) {
            queued.current = true;
            return;
          }
          incoming.closedInputs = [
            ...(incoming.closedInputs ?? []),
            ...(page.closedInputs ?? []),
          ];
        }
        if (!hasOwner()) {
          return;
        }
        // A successful queue mutation replaced this read's snapshot. Discard
        // that older response and query again without retaining deleted IDs.
        if (observed !== current.current) {
          queued.current = true;
          return;
        }
        if (
          surface === "activity" &&
          activityScope.available &&
          (!requiresNetwork || navigator.onLine) &&
          evidenceGeneration === activityGeneration.current &&
          (changes?.connected() ||
            performance.now() - readStarted < ACTIVITY_READ_WINDOW_MS)
        ) {
          setActivityRead({ generation: activityScope.generation });
        }
        const changedSource =
          incoming.header.conversationId !==
            current.current.header.conversationId ||
          incoming.header.source?.snapshotId !==
            current.current.header.source?.snapshotId;
        if (changedSource) {
          paged.current = false;
          retryHead.current = false;
          setOlderRead("ready");
          before.current = null;
          inputBefore.current = null;
          setReadingOlder(false);
          current.current = incoming;
          setRegion(current.current);
        } else if (
          (!anchor && !inputAnchor) ||
          (anchor === before.current && inputAnchor === inputBefore.current)
        ) {
          const previous = current.current;
          const merged = mergeConversationRegion(previous, incoming);
          // A missing page cursor requests the latest backend window. Once a
          // stream is exhausted, that window must not revive its older cursor.
          current.current = {
            ...merged,
            records: surface === "activity" ? incoming.records : merged.records,
            older: anchor
              ? incoming.older
              : paged.current || inputBefore.current || before.current
                ? previous.older
                : incoming.older,
            inputOlder: inputAnchor
              ? incoming.inputOlder
              : paged.current || inputBefore.current || before.current
                ? previous.inputOlder
                : incoming.inputOlder,
          };
          if (anchor || inputAnchor) {
            setOlderRead("ready");
            paged.current = true;
            before.current = null;
            inputBefore.current = null;
            setReadingOlder(false);
          }
          setRegion(current.current);
        }
        retryHead.current = false;
        if (
          (!anchor && !inputAnchor) ||
          changedSource ||
          incoming.header.state === "loading"
        ) {
          setRead(
            incoming.refill ||
              (surface === "history" && incoming.header.state === "loading")
              ? "loading"
              : "ready",
          );
        }
        if (incoming.refill) {
          queued.current = true;
        }
      } catch {
        failed = true;
        if (observed !== current.current) {
          queued.current = true;
          return;
        }
        if (
          (anchor || inputAnchor) &&
          (anchor !== before.current || inputAnchor !== inputBefore.current)
        ) {
          return;
        }
        retryHead.current = Boolean(anchor || inputAnchor);
        if (hasOwner()) {
          if (anchor || inputAnchor) {
            setOlderRead("error");
          } else {
            setRead("error");
          }
        }
      } finally {
        busy.current = false;
        if (canRead()) {
          const immediate = queued.current;
          queued.current = false;
          if (!changes || immediate || failed)
            timer.current = setTimeout(
              () => refresh.current(),
              immediate ? 0 : 1000,
            );
        } else if (owner.current && active.current) {
          // Continue with the current owner after a withdrawn read settles.
          refresh.current();
        }
      }
    }
    refresh.current = () => {
      void run();
    };
    const unsubscribe = changes?.observe((change) => {
      if (affects(change, initial.header.agentId)) refresh.current();
    });
    const reconcile =
      changes?.connected() ||
      initialFetch ||
      (activityScope.available && activityScope.generation > 0);
    if (active.current && (!changes || reconcile)) {
      timer.current = setTimeout(() => refresh.current(), reconcile ? 0 : 1000);
    }
    return () => {
      unsubscribe?.();
      generation.current += 1;
      active.current = false;
      clearTimeout(timer.current ?? void 0);
    };
  }, [
    enabled,
    visibility,
    initial.header.agentId,
    changes,
    readRegion,
    requiresNetwork,
    surface,
    initialFetch,
    activityScope,
  ]);
  useWindowEvent("offline", () => {
    if (requiresNetwork) invalidateActivity();
  });
  useWindowEvent("online", () => {
    invalidateActivity();
    refresh.current();
  });
  useWindowEvent("focus", () => refresh.current());
  const request = useCallback((): void => refresh.current(), []);
  return {
    region,
    read,
    currentActivity:
      enabled &&
      visibility === "visible" &&
      activityScope.available &&
      activityRead?.generation === activityScope.generation,
    olderRead,
    paginationReset,
    readingOlder,
    refresh: request,
    settleInput: (id, conversationId, snapshotId, accepted) => {
      current.current = settleConversationInput(
        current.current,
        id,
        conversationId,
        snapshotId,
        accepted,
      );
      setRegion(current.current);
    },
    older: () => {
      const recordAnchor =
        surface === "history" ? (current.current.older ?? null) : null;
      if (!recordAnchor && !current.current.inputOlder) {
        return;
      }
      // Admit the page even during an in-flight latest poll. run() queues it;
      // the stale latest result cannot consume or replace the page request.
      before.current = recordAnchor;
      inputBefore.current = current.current.inputOlder ?? null;
      setReadingOlder(true);
      setOlderRead("loading");
      refresh.current();
    },
    latest: () => {
      before.current = null;
      inputBefore.current = null;
      retryHead.current = false;
      setOlderRead("ready");
      setPaginationReset({});
      setReadingOlder(false);
      queued.current = true;
      refresh.current();
    },
  };
}
