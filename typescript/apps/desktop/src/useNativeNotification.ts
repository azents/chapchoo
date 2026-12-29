import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { ConversationMessageRegion } from "@chapchoo/web-core/conversation-message-types";
import type { ConversationRecord } from "@chapchoo/web-core/conversation-types";
import { nativeNotifications } from "./nativeNotifications";
import type {
  NativeNotification,
  SavedNotificationReply,
} from "./nativeNotifications";
import type { ClientScope } from "./clientProtocol";
import type { ChatOperations } from "./desktopChat";

interface NotificationChat {
  host: ClientScope | undefined;
  agentId: string;
  conversationId: string | undefined;
  snapshot: string | undefined;
  ready: boolean;
  activityReady: boolean;
  writable: boolean;
  notification: NativeNotification | undefined;
  clear: () => void;
  region: ConversationMessageRegion;
  records: ConversationRecord[];
  operations: ChatOperations;
  openFrom: (receipt: { order: bigint; receiptId: string }) => void;
  preserveHistory: () => void;
  refresh: () => void;
}

interface NotificationActions {
  replies: SavedNotificationReply[];
  issue: "unavailable" | "saved" | undefined;
  busy: boolean;
  send: (id: string) => Promise<void>;
  discard: (id: string) => void;
  clearIssue: () => void;
}

export function useNativeNotification({
  host,
  agentId,
  conversationId,
  snapshot,
  ready,
  activityReady,
  writable,
  notification,
  clear,
  region,
  records,
  operations,
  openFrom,
  preserveHistory,
  refresh,
}: NotificationChat): NotificationActions {
  const scope = useMemo(
    () =>
      conversationId
        ? {
            account: host?.account ?? null,
            host: host && {
              account: host.account,
              clientApiUrl: host.clientApiUrl,
              workspaceId: host.workspaceId,
              agentId: host.agentId,
              agentHandle: host.agentHandle,
            },
            agentId,
            conversationId,
          }
        : undefined,
    [host, agentId, conversationId],
  );
  const opened = useRef<NativeNotification | undefined>(undefined);
  const submitted = useRef(false);
  const [replies, setReplies] = useState<SavedNotificationReply[]>([]);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<"unavailable" | "saved">();
  const load = useCallback(async () => {
    if (!scope) return;
    const saved = await nativeNotifications.replies(scope);
    const outstanding = [];
    for (const reply of saved) {
      const requestId = reply.target.replyId;
      if (requestId && reply.attempted) {
        try {
          const receipt = await operations.acceptance({ ...scope, requestId });
          if (
            receipt?.requestId === requestId &&
            receipt.conversationId === scope.conversationId
          ) {
            await nativeNotifications.remove(scope, requestId);
            continue;
          }
        } catch {
          // Keep the reply until an exact receipt is available.
        }
      }
      outstanding.push(reply);
    }
    setReplies(outstanding);
  }, [operations, scope]);
  useEffect(() => {
    if (!ready || !scope) return;
    void load().catch(() => setIssue("saved"));
  }, [load, ready, scope]);
  useEffect(() => {
    if (!scope) return;
    const subscription = listen<NativeNotification>(
      "native-notification-reply-saved",
      ({ payload }) => {
        if (
          payload.agentId !== scope.agentId ||
          payload.conversationId !== scope.conversationId ||
          payload.account?.accountId !== scope.account?.accountId ||
          payload.account?.installationAddress !==
            scope.account?.installationAddress
        )
          return;
        setIssue("saved");
        void load().catch(() => setIssue("saved"));
      },
    );
    return (): void => {
      void subscription.then((stop) => stop()).catch(() => undefined);
    };
  }, [load, scope]);

  const send = useCallback(
    async (id: string) => {
      if (!scope || !writable || submitted.current) return;
      submitted.current = true;
      setBusy(true);
      setIssue(undefined);
      try {
        const receipt = await operations.acceptance({
          ...scope,
          requestId: id,
        });
        if (receipt) {
          if (
            receipt.requestId !== id ||
            receipt.conversationId !== scope.conversationId
          ) {
            setIssue("unavailable");
            return;
          }
          await nativeNotifications.remove(scope, id);
          refresh();
          return;
        }
        const reply = await nativeNotifications.claim(scope, id);
        const requestId = reply?.target.replyId;
        if (!reply || !requestId) return;
        const result = await operations.send({
          agentId: scope.agentId,
          conversationId: scope.conversationId,
          requestId,
          snapshot,
          text: reply.text,
          uploadIds: [],
        });
        if (
          result.type === "accepted" &&
          result.receipt.requestId === requestId &&
          result.receipt.conversationId === scope.conversationId
        ) {
          await nativeNotifications.remove(scope, requestId);
          refresh();
        } else {
          setIssue("saved");
        }
      } catch {
        setIssue("saved");
      } finally {
        submitted.current = false;
        setBusy(false);
        await load().catch(() => setIssue("saved"));
      }
    },
    [load, operations, refresh, scope, snapshot, writable],
  );

  useEffect(() => {
    if (
      !notification ||
      !ready ||
      !scope ||
      region.conversationId !== conversationId
    )
      return;
    if (notification.conversationId !== conversationId) {
      setIssue("unavailable");
      clear();
      return;
    }
    if (notification.permissionId) {
      if (!activityReady) return;
      const request = records.find(
        (record) =>
          record.kind === "request" &&
          record.nativeId === notification.permissionId &&
          record.responder &&
          !record.answer,
      );
      if (!request) {
        setIssue("unavailable");
      } else {
        preserveHistory();
        const row = document.getElementById(
          `conversation-${encodeURIComponent(request.key)}`,
        );
        row?.scrollIntoView({ block: "center" });
        row?.focus({ preventScroll: true });
      }
      clear();
      return;
    }
    if (!notification.receiptId || !notification.receiptOrder) {
      clear();
      return;
    }
    const receiptId = notification.receiptId;
    const order = BigInt(notification.receiptOrder);
    const present = region.messages.some(
      (message) => message.id === receiptId && message.order === order,
    );
    if (opened.current !== notification) {
      opened.current = notification;
      preserveHistory();
      if (!present) {
        openFrom({ receiptId, order });
        return;
      }
    }
    if (!present) {
      if (
        region.window.type === "after" &&
        region.window.order === order - 1n
      ) {
        setIssue("unavailable");
        clear();
      }
      return;
    }
    document
      .getElementById(`message-${encodeURIComponent(receiptId)}`)
      ?.scrollIntoView({ block: "center" });
    clear();
  }, [
    activityReady,
    clear,
    conversationId,
    notification,
    openFrom,
    preserveHistory,
    ready,
    records,
    region,
    scope,
  ]);

  function discard(id: string): void {
    if (!scope) return;
    void nativeNotifications
      .remove(scope, id)
      .then(load)
      .catch(() => setIssue("saved"));
  }

  return {
    replies,
    issue,
    busy,
    send,
    discard,
    clearIssue: (): void => setIssue(undefined),
  };
}
