"use client";
import { useChanges, affects } from "../changes";
import { mergeConversationMessages } from "@chapchoo/web-core/conversation-message-state";
import { useDocumentVisibility, useWindowEvent } from "@mantine/hooks";
import { useEffect, useState, useSyncExternalStore } from "react";
import type {
  ConversationMessageRegion,
  ConversationMessageWindow,
} from "@chapchoo/web-core/conversation-message-types";

export interface MessageReadRequest {
  agentId: string;
  expectedConversationId: string | null;
  window: ConversationMessageWindow;
  restore?: (region: ConversationMessageRegion) => void;
}

export interface MessageReader {
  region: ConversationMessageRegion;
  read: "ready" | "loading" | "error";
  olderRead: "ready" | "loading" | "error";
  readingOlder: boolean;
  paginationReset: object;
  refresh: () => void;
  older: () => void;
  latest: () => void;
  openFrom: (receipt: { order: bigint; receiptId: string }) => void;
}

type ReadMessages = (
  request: MessageReadRequest,
) => Promise<ConversationMessageRegion>;

export class MessageReadSession {
  private readonly listeners = new Set<() => void>();
  private readonly initial: ConversationMessageRegion;
  private snapshot: MessageReader;
  private fetcher: ReadMessages | undefined;
  private denied: ((error: unknown) => boolean) | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private periodic = true;
  private epoch = 0;
  private busy = false;
  private queued = false;
  private before: bigint | undefined;
  private selectLatest: boolean;
  private opening: { order: bigint; receiptId: string } | undefined;
  private retryHead = false;
  private headFailures = 0;
  private verifiedAt = 0;
  private snapshotExpiry: ReturnType<typeof setTimeout> | undefined;

  constructor(
    initial: ConversationMessageRegion,
    initialError: boolean,
    initialFetch: boolean,
  ) {
    this.initial = initial;
    this.selectLatest = initialError || initialFetch;
    this.snapshot = {
      region: initial,
      read: initialError ? "error" : initialFetch ? "loading" : "ready",
      olderRead: "ready",
      readingOlder: false,
      paginationReset: {},
      refresh: this.refresh,
      older: this.older,
      latest: this.latest,
      openFrom: this.openFrom,
    };
  }

  readonly getSnapshot = (): MessageReader => this.snapshot;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private update(change: Partial<MessageReader>): void {
    this.snapshot = { ...this.snapshot, ...change };
    this.listeners.forEach((listener) => listener());
  }

  connect(
    fetcher: ReadMessages,
    denied?: (error: unknown) => boolean,
    periodic = true,
  ): () => void {
    this.periodic = periodic;
    this.fetcher = fetcher;
    this.denied = denied;
    this.expireStale();
    const epoch = ++this.epoch;
    this.scheduleExpiry(epoch);
    if (this.selectLatest && this.snapshot.read === "loading") this.refresh();
    else if (periodic) this.timer = setTimeout(this.refresh, 1000);
    return (): void => {
      if (this.epoch !== epoch) return;
      this.pause();
    };
  }

  private pause(): void {
    this.fetcher = undefined;
    this.epoch += 1;
    this.queued = false;
    clearTimeout(this.timer);
    clearTimeout(this.snapshotExpiry);
  }

  private knownDeadline(): number {
    const { region, read } = this.snapshot;
    const offline = typeof navigator !== "undefined" && !navigator.onLine;
    const fallback =
      read === "error" || offline ? this.verifiedAt + 5 * 60_000 : Infinity;
    return Math.min(region.accessUntil ?? Infinity, fallback);
  }

  expireStale(): void {
    if (
      this.denied &&
      this.verifiedAt > 0 &&
      Date.now() >= this.knownDeadline()
    ) {
      this.expireSnapshot();
    }
  }

  private expireSnapshot(): void {
    this.verifiedAt = 0;
    this.before = undefined;
    this.opening = undefined;
    this.selectLatest = true;
    this.update({
      region: this.initial,
      read: this.snapshot.read === "error" ? "error" : "loading",
      olderRead: "ready",
      readingOlder: false,
    });
  }

  private scheduleExpiry(epoch: number): void {
    clearTimeout(this.snapshotExpiry);
    if (!this.denied || this.snapshot.region.messages.length === 0) return;
    const remaining = this.knownDeadline() - Date.now();
    if (!Number.isFinite(remaining)) return;
    const expire = (): void => {
      if (this.epoch === epoch) this.expireSnapshot();
    };
    if (remaining <= 0) expire();
    else
      this.snapshotExpiry = setTimeout(
        expire,
        Math.min(remaining, 2_147_483_647),
      );
  }

  clear(): void {
    this.pause();
    this.before = undefined;
    this.opening = undefined;
    this.selectLatest = true;
    this.retryHead = false;
    this.update({
      region: {
        ...this.initial,
        conversationId: undefined,
        messages: [],
        through: 0n,
      },
      read: "error",
      olderRead: "ready",
      readingOlder: false,
      paginationReset: {},
    });
  }

  private readonly older = (): void => {
    if (this.snapshot.region.older === void 0 || this.before !== void 0) return;
    this.before = this.snapshot.region.older;
    this.update({ readingOlder: true, olderRead: "loading" });
    this.refresh();
  };

  private readonly openFrom = (receipt: {
    order: bigint;
    receiptId: string;
  }): void => {
    this.opening = receipt;
    this.before = undefined;
    this.selectLatest = false;
    this.refresh();
  };

  private readonly latest = (): void => {
    this.opening = undefined;
    this.selectLatest = true;
    this.before = undefined;
    this.retryHead = false;
    this.update({
      readingOlder: false,
      olderRead: "ready",
      paginationReset: {},
    });
    this.refresh();
  };

  private readonly refresh = (): void => {
    if (!this.fetcher) return;
    clearTimeout(this.timer);
    if (this.busy) {
      this.queued = true;
      return;
    }
    void this.run(this.fetcher, this.epoch);
  };

  private async run(fetcher: ReadMessages, epoch: number): Promise<void> {
    this.busy = true;
    const deny = this.denied;
    const previous = this.snapshot.region;
    const requestedLatest = this.selectLatest;
    const opening = this.opening;
    const anchor = requestedLatest || this.retryHead ? undefined : this.before;
    const window: ConversationMessageWindow = requestedLatest
      ? { type: "latest" }
      : opening
        ? { type: "after", order: opening.order - 1n }
        : anchor !== void 0
          ? { type: "before", order: anchor }
          : {
              type: "after",
              order: previous.next?.order ?? previous.through,
              through: previous.next?.through,
            };
    try {
      const incoming = await fetcher({
        agentId: previous.agentId,
        expectedConversationId: previous.conversationId ?? null,
        window,
        restore: (region): void => {
          if (
            !opening &&
            epoch === this.epoch &&
            this.snapshot.read !== "ready" &&
            region.agentId === previous.agentId &&
            region.messages.length > 0
          ) {
            this.verifiedAt = Date.now();
            this.update({ region, read: "ready" });
            this.scheduleExpiry(epoch);
          }
        },
      });
      if (epoch !== this.epoch) return;
      this.verifiedAt = Date.now();
      if (opening !== this.opening) return;
      if (opening && incoming.conversationId === previous.conversationId) {
        this.opening = undefined;
        if (incoming.messages[0]?.id === opening.receiptId) {
          this.update({
            region: incoming,
            read: "ready",
            olderRead: "ready",
            readingOlder: false,
            paginationReset: {},
          });
          this.scheduleExpiry(epoch);
          this.queued ||= Boolean(incoming.next);
        }
        return;
      }
      if (opening) this.opening = undefined;
      if (anchor !== void 0 && this.selectLatest) {
        this.queued = true;
        return;
      }
      if (
        incoming.conversationId !== previous.conversationId ||
        incoming.window.type === "latest"
      ) {
        // A head refresh can supply newer speech in the same receipt slots.
        // Retain the already loaded prefix only if the windows share an
        // authoritative boundary and the owner did not select Latest.
        const first = incoming.messages[0];
        const overlap = first
          ? previous.messages.findIndex(
              (message) =>
                message.order === first.order && message.id === first.id,
            )
          : -1;
        const keepPrefix =
          window.type === "after" &&
          !this.selectLatest &&
          incoming.conversationId === previous.conversationId &&
          incoming.through >= previous.through &&
          overlap > 0 &&
          previous.messages
            .slice(overlap)
            .every(
              (message, index) =>
                message.id === incoming.messages[index]?.id &&
                message.order === incoming.messages[index]?.order,
            );
        if (!keepPrefix) this.before = undefined;
        this.selectLatest = false;
        this.retryHead = false;
        this.headFailures = 0;
        this.update({
          region: keepPrefix
            ? {
                ...incoming,
                older: previous.older,
                messages: [
                  ...previous.messages.slice(0, overlap),
                  ...incoming.messages,
                ],
              }
            : incoming,
          read: "ready",
          ...(keepPrefix
            ? {}
            : { olderRead: "ready", readingOlder: false, paginationReset: {} }),
        });
      } else {
        const region = mergeConversationMessages(previous, incoming);
        const completedOlder = anchor !== void 0 && this.before === anchor;
        if (completedOlder) this.before = undefined;
        if (anchor === void 0) {
          this.retryHead = false;
          this.headFailures = 0;
        }
        this.update({
          region,
          ...(completedOlder
            ? { olderRead: "ready", readingOlder: false }
            : {}),
          ...(anchor === void 0 ? { read: "ready" } : {}),
        });
      }
      this.scheduleExpiry(epoch);
      if (
        this.snapshot.region.next ||
        // An arrival during bounded catch-up may already have consumed
        // the queued wakeup. Probe the live head after the final page.
        (window.type === "after" && window.through !== undefined) ||
        this.before !== void 0 ||
        this.selectLatest
      )
        this.queued = true;
    } catch (error) {
      if (deny?.(error)) {
        if (epoch === this.epoch) this.clear();
        return;
      }
      if (epoch !== this.epoch) return;
      if (anchor !== void 0) {
        this.retryHead = true;
        this.update({ olderRead: "error", readingOlder: false });
      } else {
        this.headFailures += 1;
        this.update({ read: "error" });
        this.scheduleExpiry(epoch);
      }
    } finally {
      this.busy = false;
      if (this.fetcher) {
        const immediate = this.queued;
        this.queued = false;
        if (epoch !== this.epoch && immediate) {
          this.refresh();
        } else if (immediate || this.periodic || this.headFailures > 0) {
          this.timer = setTimeout(
            this.refresh,
            immediate ? 0 : Math.min(30_000, 1000 * 2 ** this.headFailures),
          );
        }
      }
    }
  }
}

export function useMessageReader(
  readMessages: ReadMessages,
  initial: ConversationMessageRegion,
  enabled: boolean,
  initialError = false,
  initialFetch = false,
  retained?: MessageReadSession,
  denied?: (error: unknown) => boolean,
): MessageReader {
  const visibility = useDocumentVisibility();
  const [owned] = useState(
    () => new MessageReadSession(initial, initialError, initialFetch),
  );
  const session = retained ?? owned;
  const changes = useChanges();
  const snapshot = useSyncExternalStore(
    session.subscribe,
    session.getSnapshot,
    session.getSnapshot,
  );
  useEffect(() => {
    if (!enabled || visibility !== "visible") return;
    const disconnect = session.connect(readMessages, denied, !changes);
    const unsubscribe = changes?.observe((change) => {
      if (affects(change, initial.agentId)) session.getSnapshot().refresh();
    });
    if (changes?.connected() && session.getSnapshot().read !== "loading") {
      session.getSnapshot().refresh();
    }
    return () => {
      unsubscribe?.();
      disconnect();
    };
  }, [
    changes,
    initial.agentId,
    denied,
    enabled,
    readMessages,
    session,
    visibility,
  ]);
  useWindowEvent("focus", snapshot.refresh);
  useWindowEvent("online", snapshot.refresh);
  return snapshot;
}
