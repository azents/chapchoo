"use client";
import { useReducedMotion } from "@mantine/hooks";
import { useCallback, useId, useLayoutEffect, useRef, useState } from "react";
import { hasMessageArrival, hasRecordArrival } from "../recordArrival";
import type { RecordArrival } from "../recordArrival";
import type { RefObject } from "react";

export interface ChatReadingPosition {
  conversationId: string;
  messageId: string;
  top: number;
}

export interface FloatingChat {
  inputId: string;
  shellRef: RefObject<HTMLDivElement | null>;
  viewportRef: RefObject<HTMLDivElement | null>;
  contentRef: RefObject<HTMLDivElement | null>;
  overlayRef: RefObject<HTMLElement | null>;
  editorRef: RefObject<HTMLDivElement | null>;
  profileRef: RefObject<HTMLDivElement | null>;
  detached: boolean;
  unseen: boolean;
  followLatest: (smooth?: boolean) => void;
  preserveHistory: () => void;
  showReceipt: (id: string) => boolean;
}
/** Measured overlay clearance and explicit latest-follow intent, independent of status size. */
export function useFloatingChat(
  conversationKey: string,
  active = true,
  updates: readonly { order: bigint }[] = [],
  requestHead?: RecordArrival,
  retained?: {
    read: () => ChatReadingPosition | undefined;
    save: (position: ChatReadingPosition | undefined) => void;
  },
): FloatingChat {
  const inputId = useId();
  const shellRef = useRef<HTMLDivElement>(null);
  const viewportRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const overlayRef = useRef<HTMLElement>(null);
  const editorRef = useRef<HTMLDivElement>(null);
  const profileRef = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const returning = useRef(false);
  const reducedMotion = useReducedMotion();
  const motionPreference = useRef(reducedMotion);
  useLayoutEffect(() => {
    motionPreference.current = reducedMotion;
  }, [reducedMotion]);
  const pinnedTop = useRef(0);
  const historyAnchor = useRef<{ element: HTMLElement; top: number } | null>(
    null,
  );
  const frame = useRef(0);
  const intentFrame = useRef(0);
  const [detached, setDetached] = useState(false);
  const [unseen, setUnseen] = useState(false);
  const previousHead = useRef({
    source: conversationKey,
    tail: updates.at(-1)?.order ?? null,
  });
  const previousRequest = useRef(requestHead);
  useLayoutEffect(() => {
    const head = {
      source: conversationKey,
      tail: updates.at(-1)?.order ?? null,
    };
    const unseenUpdate = hasMessageArrival(previousHead.current, head);
    const unseenRequest =
      previousRequest.current && requestHead
        ? hasRecordArrival(previousRequest.current, requestHead)
        : false;
    previousHead.current = head;
    previousRequest.current = requestHead;
    if ((unseenUpdate || unseenRequest) && !following.current) {
      setUnseen(true);
    }
  }, [updates, conversationKey, requestHead]);
  const schedulePin = useCallback((): void => {
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      const viewport = viewportRef.current;
      if (following.current && viewport) {
        viewport.scrollTop = viewport.scrollHeight;
        pinnedTop.current = viewport.scrollTop;
      }
    });
  }, []);
  const followLatest = useCallback(
    (smooth = false): void => {
      historyAnchor.current = null;
      const viewport = viewportRef.current;
      if (
        smooth &&
        !motionPreference.current &&
        viewport &&
        viewport.scrollHeight - viewport.clientHeight - viewport.scrollTop > 1
      ) {
        following.current = false;
        returning.current = true;
        cancelAnimationFrame(frame.current);
        viewport.scrollTo({ top: viewport.scrollHeight, behavior: "smooth" });
        return;
      }
      returning.current = false;
      following.current = true;
      setDetached(false);
      setUnseen(false);
      if (viewportRef.current) {
        viewportRef.current.scrollTop = viewportRef.current.scrollHeight;
        pinnedTop.current = viewportRef.current.scrollTop;
      }
      schedulePin();
    },
    [schedulePin],
  );
  useLayoutEffect(() => {
    if (reducedMotion && returning.current) {
      followLatest();
    }
  }, [reducedMotion, followLatest]);
  useLayoutEffect(() => {
    const shell = shellRef.current;
    const overlay = overlayRef.current;
    const viewport = viewportRef.current;
    const content = contentRef.current;
    const profile = profileRef.current;
    if (!shell || !overlay || !viewport || !content || !profile) {
      return;
    }
    const measure = (): void => {
      const anchor = historyAnchor.current;
      if (anchor?.element.isConnected) {
        const top =
          anchor.element.getBoundingClientRect().top -
          viewport.getBoundingClientRect().top;
        viewport.scrollTop += top - anchor.top;
      }
      shell.style.setProperty(
        "--composer-space",
        `${overlay.getBoundingClientRect().height}px`,
      );
      shell.style.setProperty(
        "--profile-space",
        `${Math.max(
          0,
          profile.getBoundingClientRect().bottom -
            shell.getBoundingClientRect().top,
        )}px`,
      );
      shell.toggleAttribute(
        "data-short-scroll",
        content.offsetHeight <= viewport.clientHeight,
      );
      if (following.current) {
        viewport.scrollTop = viewport.scrollHeight;
        pinnedTop.current = viewport.scrollTop;
        schedulePin();
      } else if (returning.current) {
        viewport.scrollTo({ top: viewport.scrollHeight, behavior: "smooth" });
      }
    };
    const observer = new ResizeObserver(measure);
    [overlay, viewport, content, profile].forEach((node) =>
      observer.observe(node),
    );
    measure();
    let previousScrollTop = viewport.scrollTop;
    const syncReadingPosition = (towardLatest = false): void => {
      const top = viewport.scrollTop;
      const remaining = viewport.scrollHeight - viewport.clientHeight - top;
      const passiveEnd =
        !following.current &&
        !returning.current &&
        !towardLatest &&
        remaining <= 1 &&
        top <= previousScrollTop;
      previousScrollTop = top;
      // A shrinking transcript can move the scroll offset backwards to its
      // new end. Neither the clamp nor a duplicate event acknowledges unread.
      if (passiveEnd) {
        return;
      }
      // A delayed scroll event from our own pin may see a newer animated height.
      if (following.current && top === pinnedTop.current) {
        return;
      }
      following.current = remaining <= 1;
      setDetached(!following.current);
      if (following.current) {
        returning.current = false;
        setUnseen(false);
      }
    };
    const onScroll = (): void => syncReadingPosition();
    const onIntent = (event: Event): void => {
      if (returning.current) {
        returning.current = false;
        viewport.scrollTo({ top: viewport.scrollTop, behavior: "instant" });
      }
      historyAnchor.current = null;
      cancelAnimationFrame(frame.current);
      const wasFollowing = following.current;
      following.current = false;
      cancelAnimationFrame(intentFrame.current);
      const towardLatest =
        (event instanceof WheelEvent && event.deltaY > 0) ||
        (event instanceof KeyboardEvent &&
          event.target === viewport &&
          !event.altKey &&
          !event.ctrlKey &&
          !event.metaKey &&
          (["End", "PageDown", "ArrowDown"].includes(event.key) ||
            (event.key === " " && !event.shiftKey)));
      intentFrame.current = requestAnimationFrame(() =>
        syncReadingPosition(wasFollowing || towardLatest),
      );
    };
    viewport.addEventListener("scroll", onScroll, { passive: true });
    viewport.addEventListener("wheel", onIntent, { passive: true });
    viewport.addEventListener("touchstart", onIntent, { passive: true });
    // Mantine's scrollbar is a sibling of its viewport.
    const scrollRoot = viewport.parentElement;
    scrollRoot?.addEventListener("pointerdown", onIntent, { passive: true });
    viewport.addEventListener("keydown", onIntent);
    return (): void => {
      observer.disconnect();
      returning.current = false;
      cancelAnimationFrame(frame.current);
      cancelAnimationFrame(intentFrame.current);
      viewport.removeEventListener("scroll", onScroll);
      viewport.removeEventListener("wheel", onIntent);
      viewport.removeEventListener("touchstart", onIntent);
      scrollRoot?.removeEventListener("pointerdown", onIntent);
      viewport.removeEventListener("keydown", onIntent);
    };
  }, [schedulePin, active]);
  useLayoutEffect(() => {
    const position = retained?.read();
    const viewport = viewportRef.current;
    const message =
      viewport && position?.conversationId === conversationKey
        ? Array.from(
            viewport.querySelectorAll<HTMLElement>("[data-message-id]"),
          ).find((element) => element.dataset.messageId === position.messageId)
        : undefined;
    if (viewport && position && message) {
      following.current = false;
      historyAnchor.current = { element: message, top: position.top };
      viewport.scrollTop +=
        message.getBoundingClientRect().top -
        viewport.getBoundingClientRect().top -
        position.top;
      setDetached(true);
    } else {
      followLatest();
    }
    return (): void => {
      if (!retained || !viewport || !conversationKey) return;
      const top = viewport.getBoundingClientRect().top;
      const anchor = following.current
        ? undefined
        : Array.from(
            viewport.querySelectorAll<HTMLElement>("[data-message-id]"),
          ).find((element) => element.getBoundingClientRect().bottom > top);
      const messageId = anchor?.dataset.messageId;
      retained.save(
        anchor && messageId
          ? {
              conversationId: conversationKey,
              messageId,
              top: anchor.getBoundingClientRect().top - top,
            }
          : undefined,
      );
    };
  }, [conversationKey, followLatest, retained]);
  return {
    inputId,
    shellRef,
    viewportRef,
    contentRef,
    overlayRef,
    editorRef,
    profileRef,
    detached,
    unseen,
    followLatest,
    showReceipt: (id): boolean => {
      const viewport = viewportRef.current;
      const element = document.getElementById(
        `message-${encodeURIComponent(id)}`,
      );
      if (!viewport || !element || !viewport.contains(element)) return false;
      following.current = false;
      returning.current = false;
      cancelAnimationFrame(frame.current);
      const viewportTop = viewport.getBoundingClientRect().top;
      const top = Math.max(
        viewportTop,
        profileRef.current?.getBoundingClientRect().bottom ?? 0,
      );
      historyAnchor.current = { element, top: top - viewportTop };
      viewport.scrollTop += element.getBoundingClientRect().top - top;
      setDetached(
        viewport.scrollHeight - viewport.clientHeight - viewport.scrollTop > 1,
      );
      return true;
    },
    preserveHistory: () => {
      const viewport = viewportRef.current;
      if (viewport) {
        if ((contentRef.current?.offsetHeight ?? 0) <= viewport.clientHeight) {
          return;
        }
        following.current = false;
        const top = viewport.getBoundingClientRect().top;
        const element = [
          ...viewport.querySelectorAll<HTMLElement>("[data-kind]"),
        ].find((record) => record.getBoundingClientRect().bottom > top);
        if (element) {
          historyAnchor.current = {
            element,
            top: element.getBoundingClientRect().top - top,
          };
        }
      }
    },
  };
}
