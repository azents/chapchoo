"use client";

import {
  Alert,
  Button,
  Group,
  Menu,
  Modal,
  Stack,
  Text,
  Textarea,
} from "@mantine/core";
import { useCallback, useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import { LoadingFeedback, RetryNotice } from "@chapchoo/ui/Feedback";
import { ConversationMarkdown } from "./components/ConversationMarkdown";
import type { WorkSessionClient } from "./agentTaskClient";
import type {
  WorkSessionOwnerScope,
  WorkSessionRow,
  WorkSessionTimelineItem,
} from "@chapchoo/rpc-client/wire/computers";
import { WorkSessionApprovals } from "./WorkSessionApprovals";
import classes from "./WorkSessionView.module.css";

type Copy = {
  session: string;
  agent: string;
  owner: string;
  tool: string;
  more: string;
  loading: string;
  reload: string;
  loadError: string;
  sendError: string;
  input: string;
  send: string;
  resend: string;
  resendWarning: string;
  stop: string;
  stopAll: string;
  actions: string;
  stopError: string;
  confirmStopAll: string;
  approval: string;
  fullItem: string;
  state: Readonly<Record<string, string>>;
};

type Props = {
  scope: WorkSessionOwnerScope;
  session: WorkSessionRow;
  client: WorkSessionClient;
  copy: Copy;
  locale: string;
  onBack: () => void;
  change: unknown;
};

function decode(body: Uint8Array): string {
  return new TextDecoder().decode(body);
}

function messageText(item: WorkSessionTimelineItem): string {
  if (item.instructionText != null) return item.instructionText;
  const content = item.fields.find((field) => field.name === "CONTENT");
  if (!content) return "";
  return decode(content.body)
    .split("\n")
    .map((line) => {
      if (!line) return "";
      try {
        const block: unknown = JSON.parse(line);
        if (typeof block === "string") return block;
        if (
          block != null &&
          typeof block === "object" &&
          "text" in block &&
          typeof block.text === "string"
        ) {
          return block.text;
        }
        return "";
      } catch {
        return "";
      }
    })
    .join("");
}

function fieldText(item: WorkSessionTimelineItem, name: string): string {
  const field = item.fields.find((candidate) => candidate.name === name);
  if (!field) return "";
  const raw = decode(field.body).trim();
  try {
    const value: unknown = JSON.parse(raw);
    return typeof value === "string" ? value : raw;
  } catch {
    return raw;
  }
}

function ItemBody({
  item,
  copy,
}: {
  item: WorkSessionTimelineItem;
  copy: Copy;
}) {
  const instruction =
    item.kind === "OWNER" ||
    item.kind === "AGENT" ||
    item.kind === "ASSIGNMENT";
  const sender =
    item.kind === "OWNER"
      ? copy.owner
      : item.kind === "AGENT" || item.kind === "ASSIGNMENT"
        ? copy.agent
        : "Codex";
  if (item.kind === "TOOL" || item.kind === "PLAN") {
    const title =
      fieldText(item, "TITLE") || fieldText(item, "KIND") || copy.tool;
    const output =
      fieldText(item, "TOOL_OUTPUT") ||
      fieldText(item, "LOCATIONS") ||
      fieldText(item, "DESCRIPTION") ||
      messageText(item);
    return (
      <details className={classes.tool}>
        <summary>{title}</summary>
        {output && <pre>{output}</pre>}
      </details>
    );
  }
  const text = messageText(item) || fieldText(item, "DESCRIPTION");
  if (!text) return null;
  return (
    <article className={classes.item} data-author={item.kind}>
      <Group gap="xs">
        <Text size="xs" fw={600}>
          {sender}
        </Text>
        {instruction && item.instructionState && (
          <Text size="xs" c="dimmed">
            {copy.state[item.instructionState]}
          </Text>
        )}
      </Group>
      <ConversationMarkdown text={text} />
    </article>
  );
}

function SessionItem({
  item,
  copy,
  scope,
  client,
}: {
  item: WorkSessionTimelineItem;
  copy: Copy;
  scope: WorkSessionOwnerScope;
  client: WorkSessionClient;
}) {
  const [complete, setComplete] = useState<WorkSessionTimelineItem["fields"]>();
  const [reading, setReading] = useState(false);
  const [failed, setFailed] = useState(false);
  const shortened = item.fields.some(
    (field) => BigInt(field.body.length) < field.totalBytes,
  );
  async function readFull() {
    setReading(true);
    setFailed(false);
    try {
      const fields = await Promise.all(
        item.fields.map(async (field) => {
          if (BigInt(field.body.length) >= field.totalBytes) return field;
          const parts = [field.body];
          let offset = field.body.length;
          while (BigInt(offset) < field.totalBytes) {
            const result = await client.field({
              scope,
              ordinal: item.ordinal,
              field: field.name,
              offset,
            });
            if (!result.body.length) throw new Error("Incomplete item field");
            parts.push(result.body);
            offset += result.body.length;
          }
          const body = new Uint8Array(offset);
          let filled = 0;
          for (const part of parts) {
            body.set(part, filled);
            filled += part.length;
          }
          return { ...field, body };
        }),
      );
      setComplete(fields);
    } catch {
      setFailed(true);
    } finally {
      setReading(false);
    }
  }
  return (
    <>
      <ItemBody
        item={complete ? { ...item, fields: complete } : item}
        copy={copy}
      />
      {shortened && !complete && (
        <Button
          variant="default"
          size="compact-sm"
          loading={reading}
          onClick={() => void readFull()}
        >
          {failed ? copy.reload : copy.fullItem}
        </Button>
      )}
    </>
  );
}

export function WorkSessionView({
  scope,
  session,
  client,
  copy,
  locale,
  onBack,
  change,
}: Props) {
  const [items, setItems] = useState<WorkSessionTimelineItem[]>();
  const [current, setCurrent] = useState(session);
  const [before, setBefore] = useState<bigint>();
  const history = useRef<WorkSessionTimelineItem[] | undefined>(undefined);
  const reads = useRef(Promise.resolve());
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirmAll, setConfirmAll] = useState(false);
  const [resend, setResend] = useState<WorkSessionTimelineItem>();
  const resendRequests = useRef(new Map<string, string>());
  const allRequest = useRef<string | undefined>(undefined);
  const pending = useRef<{ id: string; text: string } | undefined>(undefined);
  const active = useRef(true);
  const load = useCallback(
    (cursor?: bigint) => {
      const read = reads.current.then(async () => {
        if (!active.current) return;
        const response = await client.history({
          scope,
          before: cursor,
          limit: 24,
        });
        const previous = history.current;
        const latest = cursor == null ? previous?.at(-1)?.ordinal : undefined;
        const byOrdinal = new Map(
          previous?.map((item) => [item.ordinal, item]),
        );
        response.items.forEach((item) => byOrdinal.set(item.ordinal, item));
        let gap = response.nextBefore;
        // Bridge to the contiguous range already displayed after reconnect or resume.
        while (
          active.current &&
          latest != null &&
          gap != null &&
          gap > latest + 1n
        ) {
          const page = await client.history({ scope, before: gap, limit: 24 });
          page.items.forEach((item) => byOrdinal.set(item.ordinal, item));
          if (page.nextBefore != null && page.nextBefore >= gap) {
            throw new Error("Work session timeline cursor did not advance");
          }
          gap = page.nextBefore;
        }
        if (!active.current) return;
        if (response.session) setCurrent(response.session);
        const merged = [...byOrdinal.values()].sort((a, b) =>
          a.ordinal < b.ordinal ? -1 : a.ordinal > b.ordinal ? 1 : 0,
        );
        history.current = merged;
        setItems(merged);
        if (cursor != null || previous == null) setBefore(response.nextBefore);
      });
      reads.current = read.catch(() => undefined);
      return read;
    },
    [client, scope],
  );
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  useEffect(() => {
    void load().catch(() => {
      if (active.current) setError(copy.loadError);
    });
  }, [load, change, copy.loadError]);

  async function send(event: FormEvent) {
    event.preventDefault();
    const text = message.trim();
    if (!text || busy) return;
    const draft =
      pending.current?.text === text
        ? pending.current
        : { id: crypto.randomUUID(), text };
    pending.current = draft;
    setError("");
    setBusy(true);
    try {
      await client.instruct({ scope, requestId: draft.id, text: draft.text });
      if (!active.current) return;
      pending.current = undefined;
      setMessage((previous) => (previous.trim() === text ? "" : previous));
      await load();
    } catch {
      if (active.current) setError(copy.sendError);
    } finally {
      if (active.current) setBusy(false);
    }
  }

  async function stop(all: boolean) {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      if (all) {
        if (!scope.task) return;
        allRequest.current ??= crypto.randomUUID();
        await client.stopAll({
          agentId: scope.task.agentId,
          requestId: allRequest.current,
        });
        allRequest.current = undefined;
        setConfirmAll(false);
      } else {
        await client.stop({ scope, generation: current.generation });
      }
      await load();
    } catch {
      if (active.current) setError(copy.stopError);
    } finally {
      if (active.current) setBusy(false);
    }
  }

  async function resendInstruction() {
    const original = resend?.resendInstructionId;
    const text = resend?.instructionText;
    if (!original || !text || busy) return;
    const requestId =
      resendRequests.current.get(original) ?? crypto.randomUUID();
    resendRequests.current.set(original, requestId);
    setBusy(true);
    setError("");
    try {
      await client.instruct({
        scope,
        requestId,
        text,
        replacesInstructionId: original,
      });
      resendRequests.current.delete(original);
      if (!active.current) return;
      history.current = history.current?.map((item) =>
        item.resendInstructionId === original
          ? { ...item, resendInstructionId: undefined }
          : item,
      );
      setItems(history.current);
      setResend(undefined);
      await load();
    } catch {
      if (active.current) setError(copy.sendError);
    } finally {
      if (active.current) setBusy(false);
    }
  }

  return (
    <Stack gap="md">
      <Group wrap="nowrap" justify="space-between">
        <Button
          type="button"
          variant="default"
          onClick={onBack}
          leftSection={<NavigationIcon name="back" size="sm" />}
        >
          {copy.session}
        </Button>
        <Menu position="bottom-end">
          <Menu.Target>
            <Button variant="default" aria-label={copy.actions} disabled={busy}>
              <NavigationIcon name="stop" size="sm" />
            </Button>
          </Menu.Target>
          <Menu.Dropdown>
            {current.canStop && (
              <Menu.Item onClick={() => void stop(false)}>
                {copy.stop}
              </Menu.Item>
            )}
            <Menu.Item color="red" onClick={() => setConfirmAll(true)}>
              {copy.stopAll}
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </Group>
      <Group justify="space-between">
        <Text component="h2" fw={600}>
          {current.title}
        </Text>
        <Text size="sm" c="dimmed">
          {current.awaitingApproval ? copy.approval : copy.state[current.state]}
        </Text>
      </Group>
      {!items && !error && <LoadingFeedback message={copy.loading} />}
      {!items && error && (
        <RetryNotice
          message={error}
          retryLabel={copy.reload}
          onRetry={() =>
            void load()
              .then(() => setError(""))
              .catch(() => setError(copy.loadError))
          }
        />
      )}
      {items && error && <Alert role="alert">{error}</Alert>}
      {before != null && (
        <Button
          variant="default"
          onClick={() =>
            void load(before).catch(() => setError(copy.loadError))
          }
        >
          {copy.more}
        </Button>
      )}
      <Stack gap="md" aria-label={copy.session}>
        {items?.map((item) => (
          <div key={item.ordinal.toString()}>
            <SessionItem
              item={item}
              copy={copy}
              scope={scope}
              client={client}
            />
            {item.resendInstructionId && (
              <Button
                variant="default"
                size="compact-sm"
                disabled={busy}
                onClick={() => {
                  setError("");
                  setResend(item);
                }}
              >
                {copy.resend}
              </Button>
            )}
          </div>
        ))}
      </Stack>
      {scope.task && (
        <WorkSessionApprovals
          client={client}
          agentId={scope.task.agentId}
          sessionId={scope.sessionId}
          locale={locale}
        />
      )}
      <Modal
        opened={confirmAll}
        onClose={() => setConfirmAll(false)}
        title={copy.stopAll}
      >
        <Stack>
          <Text>{copy.confirmStopAll}</Text>
          {error && <Alert role="alert">{error}</Alert>}
          <Button color="red" loading={busy} onClick={() => void stop(true)}>
            {copy.stopAll}
          </Button>
        </Stack>
      </Modal>
      <Modal
        opened={resend != null}
        onClose={() => setResend(undefined)}
        title={copy.resend}
      >
        <Stack>
          <Text>{copy.resendWarning}</Text>
          {error && <Alert role="alert">{error}</Alert>}
          <Button loading={busy} onClick={() => void resendInstruction()}>
            {copy.resend}
          </Button>
        </Stack>
      </Modal>
      {current.canInstruct && (
        <form
          onSubmit={(event) => void send(event)}
          className={classes.compose}
        >
          <Textarea
            label={copy.input}
            value={message}
            onChange={(event) => setMessage(event.currentTarget.value)}
            autosize
            minRows={2}
            maxRows={5}
          />
          <Button type="submit" loading={busy} disabled={!message.trim()}>
            {copy.send}
          </Button>
        </form>
      )}
    </Stack>
  );
}
