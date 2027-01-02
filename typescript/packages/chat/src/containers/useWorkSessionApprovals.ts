"use client";

import { useEffect, useRef, useState } from "react";
import type {
  WorkSessionApprovalCursor,
  WorkSessionLiveApproval,
} from "@chapchoo/rpc-client/wire/computers";
import { encodeAnswer } from "@chapchoo/web-core/conversation";
import { decodeQuestion } from "@chapchoo/web-core/conversation-decode";
import {
  initialQuestionDraft,
  reviewQuestionAnswer,
} from "@chapchoo/web-core/conversation-form";
import type {
  ConversationAnswer,
  ConversationRecord,
  Question,
} from "@chapchoo/web-core/conversation-types";
import type { WorkSessionClient } from "../agentTaskClient";
import type { ConversationQuestion } from "../components/ConversationBody";
import { chatCopy } from "../copy";
import { affects, useChanges } from "../changes";

function questionFor(request: WorkSessionLiveApproval): Question {
  const source = new TextDecoder().decode(request.question).trim();
  try {
    const value: unknown = JSON.parse(source.split("\n").at(-1) ?? "");
    if (
      value &&
      typeof value === "object" &&
      "sessionId" in value &&
      typeof value.sessionId === "string"
    ) {
      return decodeQuestion(value, value.sessionId);
    }
  } catch {
    // The shared question view presents unsupported versions.
  }
  return { type: "unsupported", title: request.title };
}

export function useWorkSessionApprovals({
  client,
  agentId,
  sessionId,
  notification,
}: {
  client: WorkSessionClient;
  agentId: string;
  sessionId?: string;
  locale: string;
  notification?: { id: string; handled: () => void };
}) {
  const [requests, setRequests] = useState<WorkSessionLiveApproval[]>([]);
  const [checkedNotification, setCheckedNotification] = useState<string>();
  const [loadFailed, setLoadFailed] = useState(false);
  const retry = useRef<() => void>(() => undefined);
  const changes = useChanges();
  const notificationId = notification?.id;
  useEffect(() => {
    let active = true;
    let latest = 0;
    const refresh = async () => {
      const epoch = ++latest;
      try {
        const pending: WorkSessionLiveApproval[] = [];
        let after: WorkSessionApprovalCursor | undefined;
        do {
          const result = await client.approvals({ agentId, sessionId, after });
          if (!active || epoch !== latest) return;
          pending.push(...result.requests);
          if (
            result.nextAfter &&
            result.nextAfter.generation === after?.generation &&
            result.nextAfter.responder === after.responder
          ) {
            throw new Error("Approval cursor did not advance");
          }
          after = result.nextAfter;
        } while (after);
        if (
          notificationId &&
          !pending.some((request) => request.notificationId === notificationId)
        ) {
          const exact = await client.approvals({
            agentId,
            sessionId,
            notificationId,
            after,
          });
          if (!active || epoch !== latest) return;
          pending.push(...exact.requests);
        }
        setRequests(pending);
        setCheckedNotification(notificationId);
        setLoadFailed(false);
      } catch {
        if (!active || epoch !== latest) return;
        setLoadFailed(true);
      }
    };
    retry.current = () => void refresh();
    void refresh();
    const unsubscribe = changes?.observe((change) => {
      if (affects(change, agentId)) void refresh();
    });
    return () => {
      active = false;
      retry.current = () => undefined;
      unsubscribe?.();
    };
  }, [agentId, changes, client, notificationId, sessionId]);
  useEffect(() => {
    if (
      notification &&
      checkedNotification === notification.id &&
      !requests.some((request) => request.notificationId === notification.id)
    ) {
      notification.handled();
    }
  }, [checkedNotification, notification, requests]);
  const shown = requests.filter(
    (request) => !sessionId || request.scope?.sessionId === sessionId,
  );

  function onAccepted(request: WorkSessionLiveApproval) {
    setRequests((previous) =>
      previous.filter(
        (item) =>
          item.generation !== request.generation ||
          item.responder !== request.responder,
      ),
    );
  }
  return {
    shown,
    notification,
    onAccepted,
    loadFailed: loadFailed && (notification != null || sessionId != null),
    reload: () => retry.current(),
  };
}

export function useWorkSessionApproval({
  request,
  client,
  locale,
  focus,
  onAccepted,
}: {
  request: WorkSessionLiveApproval;
  client: WorkSessionClient;
  locale: string;
  focus?: { id: string; handled: () => void };
  onAccepted: () => void;
}) {
  const copy = chatCopy(locale);
  const appearance = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!focus || !appearance.current) return;
    appearance.current.scrollIntoView({ block: "nearest" });
    appearance.current.focus({ preventScroll: true });
    focus.handled();
  }, [focus]);
  const [question] = useState(() => questionFor(request));
  const [draft, setDraft] = useState(() => initialQuestionDraft(question));
  const [error, setError] = useState(false);
  const [expired, setExpired] = useState(false);
  useEffect(() => {
    if (request.deadlineAtMs == null) return;
    const timer = setTimeout(
      () => setExpired(true),
      Math.max(0, Number(request.deadlineAtMs) - Date.now()),
    );
    return () => clearTimeout(timer);
  }, [request.deadlineAtMs]);
  const record: ConversationRecord = {
    key: request.generation + ":" + request.responder,
    kind: "request",
    nativeId: request.responder,
    anchor: { ordinal: 1n, index: 0n },
    updatedOrdinal: 0n,
    content: [],
    locations: [],
    question,
    responder: { token: request.responder },
  };
  async function submit(exact?: ConversationAnswer) {
    if (expired || draft.state === "sending") return;
    const review = exact
      ? { answer: exact, errors: {} }
      : reviewQuestionAnswer(question, draft);
    if (!review.answer) {
      setDraft({ ...draft, errors: review.errors, state: "invalid" });
      return;
    }
    setError(false);
    setDraft({ ...draft, state: "sending", errors: {} });
    try {
      await client.answer({
        scope: request.scope,
        generation: request.generation,
        responder: request.responder,
        answer: encodeAnswer(review.answer),
      });
      onAccepted();
    } catch {
      setDraft({ ...draft, state: "editing" });
      setError(true);
    }
  }

  const controls: Parameters<typeof ConversationQuestion>[0]["controls"] = {
    drafts: { [record.key]: draft },
    onQuestionOption: (_, optionId) =>
      setDraft({ ...draft, optionId, errors: {}, state: "editing" }),
    onQuestionField: (_, name, value) =>
      setDraft({
        ...draft,
        fields: { ...draft.fields, [name]: value ?? undefined },
        errors: {},
        state: "editing",
      }),
    onAnswer: (_, answer) => void submit(answer),
  };
  return {
    appearance,
    title: request.title,
    record,
    copy,
    writable: !expired,
    controls,
    error,
  };
}
