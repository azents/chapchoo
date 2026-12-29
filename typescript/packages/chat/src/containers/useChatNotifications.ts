"use client";

import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type {
  AgentNotificationState,
  AdvanceReadPositionRequest,
  ReceiptPosition,
} from "@chapchoo/rpc-client/wire/conversations";
import type { ConversationMessageRegion } from "@chapchoo/web-core/conversation-message-types";
import type { FloatingChat } from "./useFloatingChat";

export interface ChatNotificationControls {
  count: bigint;
  muted: boolean;
  marker?: string;
  busy: boolean;
  toggle: () => void;
  interact: () => void;
  jump: () => void;
}

type ReadEvidence = {
  first: ReceiptPosition;
  last: ReceiptPosition;
  jump: boolean;
};

export function useChatNotifications({
  enabled,
  reading = true,
  state,
  region,
  floating,
  openFrom,
  advance,
  mute,
}: {
  enabled: boolean;
  reading?: boolean;
  state?: AgentNotificationState;
  region: ConversationMessageRegion;
  floating: FloatingChat;
  openFrom: (receipt: ReceiptPosition) => void;
  advance: (
    request: AdvanceReadPositionRequest & {
      scope: NonNullable<AdvanceReadPositionRequest["scope"]>;
    },
  ) => Promise<unknown>;
  mute: (muted: boolean) => Promise<unknown>;
}): ChatNotificationControls | undefined {
  const scope =
    enabled && state?.conversationId === region.conversationId
      ? state
      : undefined;
  const [visit, setVisit] = useState<{
    conversationId: string;
    marker?: string;
  }>();
  const [busy, setBusy] = useState(false);
  const positioned = useRef<string>(undefined);
  const requested = useRef<string>(undefined);
  const lastObservation = useRef<string>(undefined);
  const intent = useRef<"none" | "interact" | "jump">("none");
  const gestureHead = useRef(0n);
  const arrivedHead = useRef(0n);
  arrivedHead.current = region.messages.at(-1)?.order ?? 0n;
  const frame = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const scrollbarPointer = useRef<number>(undefined);
  const inFlight = useRef(false);
  const pending = useRef<ReadEvidence[]>([]);
  const acknowledgedThrough = useRef(0n);
  const readerVersion = useRef(0);

  useLayoutEffect(() => {
    if (
      !scope ||
      !region.conversationId ||
      visit?.conversationId === region.conversationId
    )
      return;
    setVisit({
      conversationId: region.conversationId,
      marker: scope.firstUnread?.receiptId,
    });
    positioned.current = undefined;
    requested.current = undefined;
  }, [region.conversationId, scope, visit]);

  const marker =
    visit?.conversationId === region.conversationId ? visit?.marker : undefined;
  const firstUnread = scope?.firstUnread;
  useLayoutEffect(() => {
    if (
      !reading ||
      intent.current !== "none" ||
      !marker ||
      !firstUnread ||
      marker !== firstUnread.receiptId ||
      positioned.current === marker
    )
      return;
    if (region.messages.some((message) => message.id === marker)) {
      if (floating.showReceipt(marker)) positioned.current = marker;
    } else if (requested.current !== marker) {
      requested.current = marker;
      openFrom(firstUnread);
    }
  }, [firstUnread, floating, marker, openFrom, reading, region.messages]);

  const sample = useRef<() => void>(() => {});
  sample.current = (): void => {
    if (
      !scope ||
      !reading ||
      !region.conversationId ||
      intent.current === "none" ||
      document.visibilityState !== "visible" ||
      !document.hasFocus()
    )
      return;
    const viewport = floating.viewportRef.current;
    if (!viewport) return;
    const bounds = viewport.getBoundingClientRect();
    const top = Math.max(
      bounds.top,
      floating.profileRef.current?.getBoundingClientRect().bottom ?? bounds.top,
    );
    const bottom = Math.min(
      bounds.bottom,
      floating.overlayRef.current?.getBoundingClientRect().top ?? bounds.bottom,
    );
    const visible = [
      ...viewport.querySelectorAll<HTMLElement>("[data-message-id]"),
    ].filter((item) => {
      const box = item.getBoundingClientRect();
      return (
        Math.min(box.bottom, bottom) - Math.max(box.top, top) >=
          Math.min(box.height, 24) && box.height > 0
      );
    });
    const visibleIds = new Set(visible.map((item) => item.dataset.messageId));
    const seen = region.messages.filter(
      (message) =>
        visibleIds.has(message.id) &&
        (intent.current === "jump" || message.order <= gestureHead.current),
    );
    const first = seen[0];
    const last = seen.at(-1);
    if (!first || !last) return;
    const jumpReached =
      intent.current === "jump" &&
      last.id === region.messages.at(-1)?.id &&
      !region.next;
    if (intent.current === "jump" && !jumpReached) return;
    if (jumpReached) intent.current = "none";
    const evidence = {
      first: { receiptId: first.id, order: first.order },
      last: { receiptId: last.id, order: last.order },
      jump: jumpReached,
    };
    const previous = pending.current.at(-1);
    if (
      previous &&
      !previous.jump &&
      !evidence.jump &&
      evidence.first.order <= previous.last.order + 1n &&
      previous.first.order <= evidence.last.order + 1n
    ) {
      if (evidence.first.order < previous.first.order)
        previous.first = evidence.first;
      if (evidence.last.order > previous.last.order)
        previous.last = evidence.last;
    } else {
      pending.current.push(evidence);
    }
    flush.current();
  };

  const flush = useRef<() => void>(() => {});
  flush.current = (): void => {
    if (!scope || !region.conversationId || inFlight.current) return;
    const evidence = pending.current.shift();
    if (!evidence) return;
    const { first, last, jump } = evidence;
    const firstUnreadVisible =
      !scope.firstUnread ||
      (first.order <= scope.firstUnread.order &&
        scope.firstUnread.order <= last.order);
    const through =
      jump ||
      firstUnreadVisible ||
      first.order <= scope.readThrough + 1n ||
      first.order <= acknowledgedThrough.current + 1n
        ? last
        : undefined;
    const key = [
      region.conversationId,
      first.receiptId,
      last.receiptId,
      through?.receiptId,
    ].join("/");
    if (lastObservation.current === key) {
      if (pending.current.length) {
        const version = readerVersion.current;
        queueMicrotask(() => {
          if (readerVersion.current === version) flush.current();
        });
      }
      return;
    }
    lastObservation.current = key;
    inFlight.current = true;
    const version = readerVersion.current;
    const request = {
      scope: { agentId: region.agentId, conversationId: region.conversationId },
      visible: { first, last },
      through,
    };
    const submit = async (): Promise<boolean> => {
      for (const delay of through ? [500, 1500, 3000] : []) {
        try {
          await advance(request);
          return true;
        } catch {
          await new Promise((resolve) => setTimeout(resolve, delay));
          if (readerVersion.current !== version) return false;
        }
      }
      await advance(request);
      return true;
    };
    void submit()
      .then((accepted) => {
        if (
          accepted &&
          readerVersion.current === version &&
          through &&
          through.order > acknowledgedThrough.current
        )
          acknowledgedThrough.current = through.order;
      })
      .catch(() => {
        if (
          readerVersion.current === version &&
          lastObservation.current === key
        )
          lastObservation.current = undefined;
      })
      .finally(() => {
        if (readerVersion.current !== version) return;
        inFlight.current = false;
        flush.current();
      });
  };
  const schedule = useCallback((): void => {
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => sample.current());
  }, []);
  const expireInteraction = useCallback((): void => {
    timer.current = setTimeout(() => {
      intent.current = "none";
    }, 250);
  }, []);
  const markIntent = useCallback(
    (value: "interact" | "jump"): void => {
      intent.current = value;
      gestureHead.current = arrivedHead.current;
      clearTimeout(timer.current);
      if (value === "interact" && scrollbarPointer.current === undefined)
        expireInteraction();
      schedule();
    },
    [expireInteraction, schedule],
  );
  const viewportRef = floating.viewportRef;
  // Secondary surfaces pause sampling. Already observed ranges and the
  // outstanding acknowledgement belong to the conversation.
  useLayoutEffect(() => {
    return (): void => {
      readerVersion.current += 1;
      lastObservation.current = undefined;
      inFlight.current = false;
      pending.current = [];
      acknowledgedThrough.current = 0n;
    };
  }, [enabled, region.agentId, region.conversationId]);
  useEffect(() => {
    if (scope) flush.current();
  }, [scope]);
  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport || !enabled || !reading) return;
    const onScroll = (): void => {
      if (intent.current !== "none") schedule();
    };
    const root = viewport.parentElement;
    const startDrag = (event: PointerEvent): void => {
      const scrollbar =
        event.target instanceof Element &&
        event.target.closest("[data-orientation]");
      if (!event.isTrusted || !scrollbar || scrollbar.parentElement !== root)
        return;
      scrollbarPointer.current = event.pointerId;
      markIntent("interact");
    };
    const endDrag = (event: PointerEvent): void => {
      if (scrollbarPointer.current !== event.pointerId) return;
      scrollbarPointer.current = undefined;
      if (intent.current === "interact") {
        schedule();
        expireInteraction();
      }
    };
    const cancelDrag = (): void => {
      if (scrollbarPointer.current === undefined) return;
      scrollbarPointer.current = undefined;
      intent.current = "none";
    };
    viewport.addEventListener("scroll", onScroll, { passive: true });
    root?.addEventListener("pointerdown", startDrag, true);
    window.addEventListener("pointerup", endDrag, true);
    window.addEventListener("pointercancel", endDrag, true);
    window.addEventListener("blur", cancelDrag);
    return (): void => {
      viewport.removeEventListener("scroll", onScroll);
      root?.removeEventListener("pointerdown", startDrag, true);
      window.removeEventListener("pointerup", endDrag, true);
      window.removeEventListener("pointercancel", endDrag, true);
      window.removeEventListener("blur", cancelDrag);
      scrollbarPointer.current = undefined;
      cancelAnimationFrame(frame.current);
      clearTimeout(timer.current);
      intent.current = "none";
    };
  }, [
    enabled,
    expireInteraction,
    markIntent,
    reading,
    region.conversationId,
    schedule,
    viewportRef,
  ]);
  useEffect(() => {
    if (intent.current === "jump") schedule();
  }, [region.messages, schedule]);

  if (!enabled || !state) return undefined;
  return {
    count: state.unreadCount,
    muted: state.muted,
    marker,
    busy,
    toggle: () => {
      setBusy(true);
      void mute(!state.muted)
        .catch(() => undefined)
        .finally(() => setBusy(false));
    },
    interact: () => markIntent("interact"),
    jump: () => markIntent("jump"),
  };
}
