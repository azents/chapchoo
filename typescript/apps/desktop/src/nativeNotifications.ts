import { invoke } from "@tauri-apps/api/core";
import type { AccountKey } from "./clientConnections";
import type { ClientScope } from "./clientProtocol";

export interface NativeNotification {
  account: AccountKey | null;
  agentId: string;
  teamId: string;
  conversationId: string;
  receiptOrder: string | null;
  receiptId: string | null;
  permissionId: string | null;
  replyId: string | null;
}

export interface NotificationReplyScope {
  account: AccountKey | null;
  host?: ClientScope;
  agentId: string;
  conversationId: string;
}

interface SavedReplyAttempt {
  requestId: string;
  snapshotId: string | null;
}

export interface SavedNotificationReply {
  target: NativeNotification;
  text: string;
  attempted: boolean;
  attemptTarget?: SavedReplyAttempt | null;
  retry?: SavedReplyAttempt | null;
  removalRequested?: boolean;
}

export const nativeNotifications = {
  removeAlerts(
    removal:
      | { kind: "muted"; account: AccountKey | null; agentId: string }
      | {
          kind: "read";
          account: AccountKey | null;
          agentId: string;
          conversationId: string;
          first?: string;
          last: string;
        },
  ): Promise<void> {
    return invoke("desktop_remove_native_alerts", { removal });
  },
  setAccounts(
    accounts: readonly Pick<ClientScope, "account" | "clientApiUrl">[],
  ): Promise<void> {
    return invoke("desktop_notification_scopes", {
      scopes: [
        { kind: "local" },
        ...accounts.map((scope) => ({ kind: "connected", scope })),
      ],
    });
  },
  replies(scope: NotificationReplyScope): Promise<SavedNotificationReply[]> {
    return invoke("desktop_notification_replies", { scope });
  },
  claim(
    scope: NotificationReplyScope,
    id: string,
    snapshotId: string | undefined,
  ): Promise<SavedNotificationReply | null> {
    return invoke("desktop_notification_reply_claim", {
      scope,
      id,
      snapshotId,
    });
  },
  markRemoval(scope: NotificationReplyScope, id: string): Promise<void> {
    return invoke("desktop_notification_reply_mark_removal", { scope, id });
  },
  remove(scope: NotificationReplyScope, id: string): Promise<void> {
    return invoke("desktop_notification_reply_remove", { scope, id });
  },
};

const notificationCopy = {
  en: {
    unavailable: "This notification is no longer available.",
    saved: "Open activity to review saved notification replies.",
    heading: "Saved replies",
    retry: "Send again",
    duplicate:
      "The original reply may have been sent. Sending it again could create a duplicate.",
    cancel: "Cancel",
    discard: "Delete",
  },
  ko: {
    unavailable: "이 알림을 더 이상 열 수 없습니다.",
    saved: "작업 상태에서 저장된 알림 답장을 확인하세요.",
    heading: "저장된 답장",
    retry: "다시 보내기",
    duplicate:
      "이미 전송된 답장일 수 있습니다. 다시 보내면 같은 답장이 두 번 표시될 수 있습니다.",
    cancel: "취소",
    discard: "삭제",
  },
  ja: {
    unavailable: "この通知はもう開けません。",
    saved: "アクティビティで保存済みの通知返信を確認してください。",
    heading: "保存済みの返信",
    retry: "もう一度送信",
    duplicate:
      "元の返信は送信済みかもしれません。再送すると同じ返信が重複することがあります。",
    cancel: "キャンセル",
    discard: "削除",
  },
  fr: {
    unavailable: "Cette notification n’est plus disponible.",
    saved: "Ouvrez l’activité pour consulter les réponses enregistrées.",
    heading: "Réponses enregistrées",
    retry: "Renvoyer",
    duplicate:
      "La réponse a peut-être déjà été envoyée. La renvoyer peut créer un doublon.",
    cancel: "Annuler",
    discard: "Supprimer",
  },
};

export function nativeNotificationCopy(
  locale: string,
): typeof notificationCopy.en {
  const language = locale.toLowerCase().split("-")[0];
  if (language === "ko" || language === "ja" || language === "fr") {
    return notificationCopy[language];
  }
  return notificationCopy.en;
}
