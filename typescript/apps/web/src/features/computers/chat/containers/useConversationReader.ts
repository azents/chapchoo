"use client";

import { useConversationReader as useSharedConversationReader } from "@chapchoo/chat/containers/useConversationReader";
import { useCallback } from "react";
import { trpc } from "@/shared/rpc/client";
import type { ReadConversationRegion } from "@chapchoo/chat/containers/useConversationReader";
import type { ConversationRegion } from "@chapchoo/web-core/conversation-types";

export function useConversationReader(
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
): ReturnType<typeof useSharedConversationReader> {
  const utils = trpc.useUtils();
  const readRegion = useCallback<ReadConversationRegion>(
    ({ before, known, inputBefore, ...input }, kind) => {
      const scope = {
        ...input,
        inputBefore: inputBefore
          ? {
              acceptedAt: String(inputBefore.acceptedAt),
              requestId: inputBefore.requestId,
            }
          : void 0,
      };
      const options = { staleTime: 0, retry: false as const };
      return kind === "activity"
        ? utils.conversations.activity.fetch(scope, options)
        : utils.conversations.region.fetch(
            {
              ...scope,
              before: before
                ? {
                    ordinal: String(before.ordinal),
                    index: String(before.index),
                  }
                : void 0,
              known: known?.map(({ key, updatedOrdinal }) => ({
                key,
                updatedOrdinal: String(updatedOrdinal),
              })),
            },
            options,
          );
    },
    [utils],
  );
  return useSharedConversationReader(
    readRegion,
    initial,
    enabled,
    surface,
    stopLookup,
    initialFetch,
    activityAvailable,
    initialError,
  );
}
