import { useVoiceCall } from "@chapchoo/chat/containers/useVoiceCall";
import { trpc } from "@/shared/rpc/client";
import { requestCode } from "@/shared/rpc/request-error";
import type { ChatProps } from "../types";

export function useChatCall(
  agentId: string,
  refreshMessages: () => void,
  canStart: boolean,
  conversationId?: string,
  nativeSession?: string,
): ChatProps["voice"] {
  // A late grant must settle so the shared session can retire it.
  const { client } = trpc.useUtils();
  const rpc = client.conversations;
  return useVoiceCall(
    {
      lease: (scope, action) => rpc.callLease.mutate({ ...scope, action }),
      exchange: (scope, signal) =>
        rpc.exchangeCallOffer.mutate(scope, { signal }),
      captions: (scope, signal) =>
        rpc.readCallCaptions.mutate(scope, { signal }),
      authenticationFailed: (error) => requestCode(error) === "UNAUTHORIZED",
      retryCaptions: (error) => {
        const code = requestCode(error);
        return (
          code === null ||
          code === "TOO_MANY_REQUESTS" ||
          code === "SERVICE_UNAVAILABLE" ||
          code === "TIMEOUT"
        );
      },
    },
    agentId,
    refreshMessages,
    canStart,
    conversationId,
    nativeSession,
  );
}
