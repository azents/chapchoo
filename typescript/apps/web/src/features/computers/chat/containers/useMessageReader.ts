"use client";

import { useMessageReader as useSharedMessageReader } from "@chapchoo/chat/containers/useMessageReader";
import { useCallback } from "react";
import { trpc } from "@/shared/rpc/client";
import type {
  MessageReader,
  MessageReadRequest,
} from "@chapchoo/chat/containers/useMessageReader";
import type { ConversationMessageRegion } from "@chapchoo/web-core/conversation-message-types";

export type { MessageReader } from "@chapchoo/chat/containers/useMessageReader";

export function useMessageReader(
  initial: ConversationMessageRegion,
  teamId: string,
  enabled: boolean,
  initialError = false,
): MessageReader {
  const utils = trpc.useUtils();
  const readMessages = useCallback(
    ({
      window,
      agentId,
      expectedConversationId,
    }: MessageReadRequest): Promise<ConversationMessageRegion> => {
      return utils.conversations.messages.fetch(
        {
          agentId,
          teamId,
          expectedConversationId,
          window:
            window.type === "latest"
              ? window
              : {
                  type: window.type,
                  order: String(window.order),
                  ...(window.type === "after" && window.through !== void 0
                    ? { through: String(window.through) }
                    : {}),
                },
        },
        { staleTime: 0, retry: false },
      );
    },
    [teamId, utils],
  );
  return useSharedMessageReader(readMessages, initial, enabled, initialError);
}
