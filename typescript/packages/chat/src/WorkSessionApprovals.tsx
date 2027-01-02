"use client";

import { Alert, Stack, Text } from "@mantine/core";
import { useEffect, useRef, useState } from "react";
import type { WorkSessionLiveApproval } from "@chapchoo/rpc-client/wire/computers";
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
import type { WorkSessionClient } from "./agentTaskClient";
import { ConversationQuestion } from "./components/ConversationBody";
import { chatCopy } from "./copy";
import { affects, useChanges } from "./changes";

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

export function WorkSessionApprovals({
  client,
  agentId,
  sessionId,
  locale,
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
  const changes = useChanges();
  const notificationId = notification?.id;
  useEffect(() => {
    let active = true;
    let latest = 0;
    const refresh = async () => {
      const epoch = ++latest;
      const result = await client.approvals({ agentId }).catch(() => undefined);
      if (active && epoch === latest) {
        setRequests(result?.requests ?? []);
        setCheckedNotification(notificationId);
      }
    };
    void refresh();
    const unsubscribe = changes?.observe((change) => {
      if (affects(change, agentId)) void refresh();
    });
    return () => {
      active = false;
      unsubscribe?.();
    };
  }, [agentId, changes, client, notificationId]);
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
  if (shown.length === 0) return null;
  return (
    <Stack gap="sm">
      {shown.map((request) => (
        <WorkSessionApproval
          key={request.generation + ":" + request.responder}
          request={request}
          client={client}
          locale={locale}
          focus={
            request.notificationId === notification?.id
              ? notification
              : undefined
          }
          onAccepted={() =>
            setRequests((previous) =>
              previous.filter(
                (item) =>
                  item.generation !== request.generation ||
                  item.responder !== request.responder,
              ),
            )
          }
        />
      ))}
    </Stack>
  );
}

function WorkSessionApproval({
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
  return (
    <Stack gap={4} ref={appearance} tabIndex={-1} aria-label={request.title}>
      <Text size="sm" fw={600}>
        {request.title}
      </Text>
      <ConversationQuestion
        record={record}
        copy={copy}
        writable={!expired}
        controls={{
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
        }}
      />
      {error && <Alert role="alert">{copy.invalid}</Alert>}
    </Stack>
  );
}
