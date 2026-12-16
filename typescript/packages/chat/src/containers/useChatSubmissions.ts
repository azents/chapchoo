"use client";
import { useCallback, useEffect, useState } from "react";
import type {
  ChatSubmission,
  ConversationControls,
  MessageControls,
} from "../types";

type Draft = Omit<ChatSubmission, "fileNames"> & { files: File[] };

function submission({
  agentId,
  conversationId,
  awaitingFirstHeader,
  requestId,
  text,
  files,
}: Draft): ChatSubmission {
  return {
    agentId,
    conversationId,
    awaitingFirstHeader,
    requestId,
    text,
    fileNames: files.map((file) => file.name),
  };
}

export function useChatSubmissions(
  { header, inputs }: ConversationControls["region"],
  { messages }: MessageControls["region"],
  initial?: Draft,
  retained?: { submissions: ChatSubmission[] },
): {
  submissions: ChatSubmission[];
  enqueue: (draft: Draft) => void;
  reject: (requestId: string) => void;
} {
  const [pending, setPending] = useState<ChatSubmission[]>(() => {
    const saved = retained?.submissions ?? [];
    return initial &&
      !saved.some((item) => item.requestId === initial.requestId)
      ? [...saved, submission(initial)]
      : saved;
  });
  useEffect(() => {
    if (retained) retained.submissions = pending;
  }, [retained, pending]);
  const reject = useCallback((requestId: string) => {
    setPending((current) =>
      current.filter((item) => item.requestId !== requestId),
    );
  }, []);

  // A queue entry can close before the transcript read catches up.
  // Keep the local copy until a message or a terminal failure replaces it.
  useEffect(() => {
    if (!pending.length) return;
    const remaining = pending.filter(
      (item) =>
        !messages.some(
          (message) => message.sourceInputRequestId === item.requestId,
        ) &&
        !inputs?.some(
          (input) =>
            input.requestId === item.requestId &&
            input.observation === "failed",
        ),
    );
    if (remaining.length !== pending.length) setPending(remaining);
  }, [inputs, messages, pending]);

  return {
    submissions: pending.filter(
      (item) =>
        item.agentId === header.agentId &&
        (!item.conversationId ||
          (!header.conversationId && item.awaitingFirstHeader) ||
          item.conversationId === header.conversationId) &&
        !inputs?.some((input) => input.requestId === item.requestId) &&
        !messages.some(
          (message) => message.sourceInputRequestId === item.requestId,
        ),
    ),
    enqueue(draft) {
      const item = submission(draft);
      setPending((current) => [...current, item]);
    },
    reject,
  };
}
