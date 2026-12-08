import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import {
  Alert,
  Button,
  Group,
  Stack,
  Text,
  Textarea,
  Title,
} from "@mantine/core";
import { useEffect, useRef, useState } from "react";
import { desktop, desktopError } from "./desktop";
import classes from "./desktop.module.css";
import type {
  Agent,
  Approval,
  Conversation,
  InputAttempt,
  InputStatus,
  MessageReceipt,
  SubmittedInput,
} from "./desktop";
import type { FormEvent, ReactElement, RefObject } from "react";

type Message = MessageReceipt & { body: string };
type Pending = SubmittedInput & { requestId: string };

interface AgentConversationViewProps {
  agent: Agent;
  conversation: Conversation | null;
  messages: Message[];
  draft: string;
  ready: boolean;
  outstanding: InputAttempt | null;
  pending: Pending | null;
  delivery: InputStatus | null;
  sending: boolean;
  answering: string | null;
  stopping: boolean;
  stoppedWork: string | null;
  error: string | null;
  readError: string | null;
  hasOlder: boolean;
  olderBusy: boolean;
  end: RefObject<HTMLDivElement | null>;
  setDraft: (value: string) => void;
  send: (event: FormEvent) => void;
  retry: () => void;
  resume: () => void;
  stop: () => void;
  answer: (approval: Approval, optionId: string) => void;
  loadOlder: () => void;
}

function useAgentConversationContainer({
  agent,
  attempts,
}: {
  agent: Agent;
  attempts: Map<string, InputAttempt>;
}): AgentConversationViewProps {
  const [outstanding, setOutstanding] = useState(
    () => attempts.get(agent.id) ?? null,
  );
  const [ready, setReady] = useState(false);
  const [conversation, setConversation] = useState<Conversation | null>(null);
  const [messages, setMessages] = useState<Message[]>([]);
  const [draft, setDraft] = useState(
    outstanding?.kind === "send" ? outstanding.draft.text : "",
  );
  const [pending, setPending] = useState<Pending | null>(null);
  const [delivery, setDelivery] = useState<InputStatus | null>(null);
  const [sending, setSending] = useState(false);
  const [answering, setAnswering] = useState<string | null>(null);
  const [stopping, setStopping] = useState(false);
  const [stoppedWork, setStoppedWork] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [readError, setReadError] = useState<string | null>(null);
  const [hasOlder, setHasOlder] = useState(false);
  const [olderBusy, setOlderBusy] = useState(false);
  const end = useRef<HTMLDivElement>(null);
  const cache = useRef(new Map<string, Message>());
  const pendingRef = useRef<Pending | null>(null);
  const stopRequest = useRef<{ workId: string; requestId: string } | null>(
    null,
  );
  const active = useRef(true);
  const lastMessageId = messages.at(-1)?.id;

  useEffect(() => {
    const lifetime = new AbortController();
    const cancelled = (): boolean => lifetime.signal.aborted;
    active.current = true;
    let timer: number | undefined;
    async function poll(): Promise<void> {
      try {
        const requestId =
          attempts.get(agent.id)?.draft.requestId ??
          pendingRef.current?.requestId;
        const loaded = await desktop.conversation(agent.id, null, requestId);
        if (cancelled()) return;
        setConversation(loaded);
        setReadError(null);
        if (loaded) {
          const entries = await Promise.all(
            loaded.messages.map(async (receipt) => {
              const known = cache.current.get(receipt.id);
              if (known) return known;
              return {
                ...receipt,
                body: await desktop.readMessage(
                  agent.id,
                  loaded.id,
                  receipt.id,
                ),
              };
            }),
          );
          if (cancelled()) return;
          for (const message of entries) cache.current.set(message.id, message);
          setMessages(
            [...cache.current.values()].sort(
              (first, second) => first.order - second.order,
            ),
          );
          setHasOlder(
            (old) =>
              old ||
              ((entries[0]?.order ?? 0) > 1 &&
                cache.current.size === entries.length),
          );
        }
        const retained = loaded?.pendingInput;
        const attempted = attempts.get(agent.id);
        if (
          attempted &&
          ((requestId === attempted.draft.requestId &&
            loaded?.completedInput) ||
            retained?.requestId === attempted.draft.requestId)
        ) {
          attempts.delete(agent.id);
          setOutstanding(null);
          setError(null);
          if (attempted.kind === "send") {
            setDraft((value) => (value === attempted.draft.text ? "" : value));
          }
        }
        const owned = pendingRef.current;
        if (
          retained &&
          (!owned ||
            owned.id === retained.id ||
            retained.requestId === attempted?.draft.requestId)
        ) {
          pendingRef.current = retained;
          setPending(retained);
          setDelivery(retained.status);
        } else if (
          owned &&
          requestId === owned.requestId &&
          loaded?.completedInput
        ) {
          pendingRef.current = null;
          setPending(null);
          setDelivery(null);
        }
        setReady(true);
      } catch (failure) {
        if (!cancelled()) setReadError(desktopError(failure));
      } finally {
        if (!cancelled())
          timer = window.setTimeout(() => {
            void poll();
          }, 900);
      }
    }
    void poll();
    return (): void => {
      lifetime.abort();
      active.current = false;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [agent.id, attempts]);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [lastMessageId]);

  function dispatch(attempt: InputAttempt): void {
    attempts.set(agent.id, attempt);
    setOutstanding(attempt);
    setSending(true);
    setError(null);
    void desktop
      .submitInput(attempt)
      .then((accepted) => {
        if (!active.current || attempts.get(agent.id) !== attempt) return;
        attempts.delete(agent.id);
        const tracked = { ...accepted, requestId: attempt.draft.requestId };
        pendingRef.current = tracked;
        setPending(tracked);
        setDelivery(null);
        setOutstanding(null);
        if (attempt.kind === "send") {
          setDraft((value) => (value === attempt.draft.text ? "" : value));
        }
      })
      .catch((failure: unknown) => {
        if (active.current && attempts.get(agent.id) === attempt) {
          if (failure === "invalid_input") {
            attempts.delete(agent.id);
            setOutstanding(null);
          }
          setError(desktopError(failure));
        }
      })
      .finally(() => {
        if (active.current) setSending(false);
      });
  }

  function send(event: FormEvent): void {
    event.preventDefault();
    if (!ready || sending || conversation?.source === "loading") {
      return;
    }
    const existing = attempts.get(agent.id);
    if (existing) {
      dispatch(existing);
      return;
    }
    if (pending || !draft.trim()) return;
    dispatch({
      kind: "send",
      draft: {
        agentId: agent.id,
        requestId: crypto.randomUUID(),
        text: draft,
        conversationId: conversation?.id ?? null,
        snapshot: conversation?.snapshot ?? null,
      },
    });
  }

  function retry(): void {
    if (
      !pending ||
      sending ||
      attempts.has(agent.id) ||
      delivery?.delivery !== "failed"
    )
      return;
    dispatch({
      kind: "retry",
      draft: {
        agentId: agent.id,
        conversationId: pending.conversationId,
        snapshot: conversation?.snapshot ?? null,
        originalInputId: pending.id,
        originalRequestId: pending.requestId,
        requestId: crypto.randomUUID(),
      },
    });
  }

  function resume(): void {
    if (!pending || sending || !delivery?.needsExecution) return;
    setSending(true);
    setError(null);
    void desktop
      .resumeInput(agent.id, pending)
      .catch((failure: unknown) => {
        if (active.current) setError(desktopError(failure));
      })
      .finally(() => {
        if (active.current) setSending(false);
      });
  }

  function answer(approval: Approval, optionId: string): void {
    if (!conversation?.snapshot || answering) return;
    setAnswering(approval.responderToken);
    setError(null);
    void desktop
      .answer({
        agentId: agent.id,
        conversationId: conversation.id,
        snapshot: conversation.snapshot,
        requestId: crypto.randomUUID(),
        responderToken: approval.responderToken,
        optionId,
      })
      .then(() =>
        setConversation((latest) =>
          latest
            ? {
                ...latest,
                approvals: latest.approvals.filter(
                  (item) => item.responderToken !== approval.responderToken,
                ),
              }
            : latest,
        ),
      )
      .catch((failure: unknown) => setError(desktopError(failure)))
      .finally(() => setAnswering(null));
  }

  function stop(): void {
    const workId = conversation?.activeWorkId;
    const snapshot = conversation?.snapshot;
    if (
      !conversation ||
      !workId ||
      !snapshot ||
      stopping ||
      stoppedWork === workId
    )
      return;
    const requestId =
      stopRequest.current?.workId === workId
        ? stopRequest.current.requestId
        : crypto.randomUUID();
    stopRequest.current = { workId, requestId };
    setStopping(true);
    setError(null);
    void desktop
      .stop({
        agentId: agent.id,
        conversationId: conversation.id,
        snapshot,
        workId,
        requestId,
      })
      .then(() => {
        if (active.current) setStoppedWork(workId);
      })
      .catch((failure: unknown) => {
        if (failure === "stop_rejected") stopRequest.current = null;
        if (active.current) setError(desktopError(failure));
      })
      .finally(() => {
        if (active.current) setStopping(false);
      });
  }

  function loadOlder(): void {
    const first = messages[0];
    if (!first || olderBusy) return;
    setOlderBusy(true);
    void desktop
      .conversation(agent.id, first.order)
      .then(async (page) => {
        if (!page) return;
        const next = await Promise.all(
          page.messages.map(async (receipt) => ({
            ...receipt,
            body: await desktop.readMessage(agent.id, page.id, receipt.id),
          })),
        );
        if (!active.current) return;
        for (const message of next) cache.current.set(message.id, message);
        setMessages(
          [...cache.current.values()].sort(
            (left, right) => left.order - right.order,
          ),
        );
        setHasOlder((next[0]?.order ?? 0) > 1);
      })
      .catch((failure: unknown) => setError(desktopError(failure)))
      .finally(() => setOlderBusy(false));
  }

  return {
    agent,
    conversation,
    messages,
    draft,
    ready,
    outstanding,
    pending,
    delivery,
    sending,
    answering,
    stopping,
    stoppedWork,
    error,
    readError,
    hasOlder,
    olderBusy,
    end,
    setDraft,
    send,
    retry,
    resume,
    stop,
    answer,
    loadOlder,
  };
}

function AgentConversationView({
  agent,
  conversation,
  messages,
  draft,
  ready,
  outstanding,
  pending,
  delivery,
  sending,
  answering,
  stopping,
  stoppedWork,
  error,
  readError,
  hasOlder,
  olderBusy,
  end,
  setDraft,
  send,
  retry,
  resume,
  stop,
  answer,
  loadOlder,
}: AgentConversationViewProps): ReactElement {
  return (
    <AgentTheme palette={agent.paletteKey}>
      <div className={classes.conversation}>
        <Group gap="sm" className={classes.conversationHeader}>
          <CharacterArtwork
            assetKey={agent.imageAssetKey}
            className={classes.portrait}
          />
          <Stack gap={0}>
            <Title order={1}>{agent.name}</Title>
            <Text size="sm" c="dimmed">
              @{agent.handle}
            </Text>
          </Stack>
        </Group>
        <section aria-label="Conversation" className={classes.thread}>
          {readError && (
            <Alert role="alert" color="red">
              {readError}
            </Alert>
          )}
          {hasOlder && (
            <Button variant="subtle" loading={olderBusy} onClick={loadOlder}>
              Earlier messages
            </Button>
          )}
          {messages.length === 0 && !pending && (
            <Text c="dimmed">Send a message to start a conversation.</Text>
          )}
          {messages.map((message) => (
            <div
              className={classes.message}
              data-role={message.role}
              key={message.id}
            >
              <Text size="xs" c="dimmed" fw={600}>
                {message.role === "user" ? "You" : agent.name}
              </Text>
              <Text className={classes.messageBody}>{message.body}</Text>
            </div>
          ))}
          {conversation?.approvals.map((approval) => (
            <Alert
              key={approval.responderToken}
              title={approval.title}
              className={classes.approval}
            >
              {approval.description && (
                <Text size="sm" className={classes.messageBody}>
                  {approval.description}
                </Text>
              )}
              <Group gap="xs" mt="sm">
                {approval.choices.map((choice) => (
                  <Button
                    size="sm"
                    variant="light"
                    key={choice.id}
                    disabled={answering !== null}
                    onClick={() => answer(approval, choice.id)}
                  >
                    {choice.label}
                  </Button>
                ))}
              </Group>
            </Alert>
          ))}
          <div ref={end} />
        </section>
        <form onSubmit={send} className={classes.composer}>
          {conversation?.activeWorkId && (
            <Group justify="flex-end">
              <Button
                type="button"
                size="sm"
                variant="light"
                loading={stopping}
                disabled={stoppedWork === conversation.activeWorkId}
                onClick={stop}
              >
                Stop
              </Button>
            </Group>
          )}
          {(pending || conversation?.activity === "running") &&
            delivery?.delivery !== "failed" &&
            !delivery?.needsExecution && (
              <Text size="sm" c="dimmed" role="status">
                {delivery?.delivery === "possible_forwarding"
                  ? "Waiting for Codex…"
                  : "Codex is working…"}
              </Text>
            )}
          {delivery?.needsExecution && (
            <Group justify="space-between">
              <Text size="sm">This message is waiting to run.</Text>
              <Button
                type="button"
                size="sm"
                variant="light"
                loading={sending}
                onClick={resume}
              >
                Resume message
              </Button>
            </Group>
          )}
          {error && (
            <Alert color="red" role="alert">
              {error}
            </Alert>
          )}
          {delivery?.delivery === "failed" && (
            <Alert color="red" role="alert">
              <Group justify="space-between">
                <Text size="sm">
                  {delivery.preparationFailure
                    ? desktopError(delivery.preparationFailure)
                    : "The message could not be delivered."}
                </Text>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  loading={sending}
                  disabled={outstanding !== null}
                  onClick={retry}
                >
                  Retry message
                </Button>
              </Group>
            </Alert>
          )}
          <Group gap="xs" align="end" wrap="nowrap">
            <Textarea
              aria-label="Message"
              flex={1}
              autosize
              minRows={1}
              maxRows={5}
              value={draft}
              disabled={outstanding !== null}
              placeholder={`Message ${agent.name}`}
              onChange={(event) => setDraft(event.currentTarget.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
                  event.preventDefault();
                  event.currentTarget.form?.requestSubmit();
                }
              }}
            />
            <Button
              type="submit"
              loading={sending}
              disabled={
                !ready ||
                (outstanding === null && (pending !== null || !draft.trim())) ||
                conversation?.source === "loading"
              }
            >
              {outstanding ? "Retry submission" : "Send"}
            </Button>
          </Group>
        </form>
      </div>
    </AgentTheme>
  );
}

export const AgentConversation = createReactContainer(
  "AgentConversation",
  useAgentConversationContainer,
  AgentConversationView,
);
