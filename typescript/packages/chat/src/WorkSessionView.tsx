"use client";

import { useEffect, useLayoutEffect, useRef } from "react";
import { z } from "zod";
import {
  ActionIcon,
  Alert,
  Button,
  Group,
  Modal,
  Stack,
  Text,
  Textarea,
} from "@mantine/core";
import { ChatIcon } from "./components/ChatIcon";
import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import { LoadingFeedback, RetryNotice } from "@chapchoo/ui/Feedback";
import { ConversationMarkdown } from "./components/ConversationMarkdown";
import type { WorkSessionTimelineItem } from "@chapchoo/rpc-client/wire/computers";
import { useWorkSessionView } from "./containers/useWorkSessionView";
import type {
  WorkSessionViewCopy as Copy,
  WorkSessionViewProps,
} from "./containers/useWorkSessionView";
import classes from "./WorkSessionView.module.css";

function decode(body: Uint8Array): string {
  return new TextDecoder().decode(body);
}

function blockText(line: string): string | undefined {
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
  } catch {
    return undefined;
  }
  return undefined;
}

function messageText(item: WorkSessionTimelineItem): string {
  if (item.instructionText != null) return item.instructionText;
  const content = item.fields.find((field) => field.name === "CONTENT");
  return content
    ? decode(content.body).split("\n").map(blockText).join("")
    : "";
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

const command = z.object({ command: z.string(), cwd: z.string().optional() });
const commandResult = z.object({
  aggregatedOutput: z.string().nullish(),
  exitCode: z.number().int().nullish(),
});
const fileChanges = z.array(z.object({ path: z.string(), diff: z.string() }));
const planSteps = z.array(
  z.object({
    step: z.string(),
    status: z.enum(["pending", "inProgress", "completed"]),
  }),
);

function parsedField<T>(
  item: WorkSessionTimelineItem,
  name: string,
  schema: z.ZodType<T>,
): T | undefined {
  try {
    return schema.safeParse(JSON.parse(fieldText(item, name))).data;
  } catch {
    return undefined;
  }
}

function ItemBody({
  item,
  copy,
  agent,
}: {
  agent: WorkSessionViewProps["agent"];
  item: WorkSessionTimelineItem;
  copy: Copy;
}) {
  const assignment = item.kind === "AGENT" || item.kind === "ASSIGNMENT";
  const instruction = item.kind === "OWNER" || assignment;
  const sender =
    item.kind === "OWNER" ? copy.owner : assignment ? agent.name : "Codex";
  if (item.kind === "PLAN") {
    const steps = parsedField(item, "TOOL_OUTPUT", planSteps);
    const text = messageText(item);
    if (!steps?.length && !text) return null;
    return (
      <details className={classes.tool}>
        <summary>
          {copy.plan}
          {steps?.length
            ? ` · ${steps.filter((step) => step.status === "completed").length}/${steps.length}`
            : ""}
        </summary>
        {steps?.length ? (
          <ul className={classes.planSteps}>
            {steps.map((step, index) => (
              <li key={index}>
                <span aria-label={copy.planState[step.status]}>
                  {step.status === "completed"
                    ? "✓"
                    : step.status === "inProgress"
                      ? "◉"
                      : "○"}
                </span>{" "}
                {step.step}
              </li>
            ))}
          </ul>
        ) : (
          <ConversationMarkdown text={text} />
        )}
      </details>
    );
  }
  if (item.kind === "TOOL") {
    const title =
      fieldText(item, "TITLE") || fieldText(item, "KIND") || copy.tool;
    const execution = parsedField(item, "TOOL_INPUT", command);
    const result = execution && parsedField(item, "TOOL_OUTPUT", commandResult);
    const patches = parsedField(item, "TOOL_INPUT", fileChanges);
    const output =
      fieldText(item, "TOOL_OUTPUT") ||
      fieldText(item, "LOCATIONS") ||
      fieldText(item, "DESCRIPTION") ||
      messageText(item);
    return (
      <details className={classes.tool}>
        <summary>{title}</summary>
        {execution ? (
          <>
            {execution.cwd && (
              <Text size="xs" c="dimmed">
                {execution.cwd}
              </Text>
            )}
            <pre>{execution.command}</pre>
            {result?.aggregatedOutput && <pre>{result.aggregatedOutput}</pre>}
            {result?.exitCode != null && (
              <Text size="xs">
                {copy.exitCode} {result.exitCode}
              </Text>
            )}
          </>
        ) : patches?.length ? (
          patches.map(({ path, diff }, index) => {
            const lines = diff.split("\n");
            const additions = lines.filter(
              (line) => line.startsWith("+") && !line.startsWith("+++"),
            ).length;
            const removals = lines.filter(
              (line) => line.startsWith("-") && !line.startsWith("---"),
            ).length;
            return (
              <section key={index}>
                <Text size="sm" fw={600}>
                  {path} · +{additions} −{removals}
                </Text>
                <pre>{diff}</pre>
              </section>
            );
          })
        ) : (
          output && <pre>{output}</pre>
        )}
      </details>
    );
  }
  const text = messageText(item) || fieldText(item, "DESCRIPTION");
  if (!text) return null;
  return (
    <article className={classes.item} data-author={item.kind}>
      <Group gap="xs" justify={item.kind === "OWNER" ? "flex-end" : undefined}>
        {assignment && (
          <CharacterArtwork
            basePath={agent.basePath}
            assetKey={agent.assetKey}
            className={classes.senderAvatar}
          />
        )}
        <Text size="xs" fw={600}>
          {sender}
        </Text>
        {assignment && (
          <Text size="xs" c="dimmed">
            {copy.assignment}
          </Text>
        )}
        {instruction && item.instructionState && (
          <Text size="xs" c="dimmed">
            {copy.state[item.instructionState]}
          </Text>
        )}
      </Group>
      <div className={item.kind === "OWNER" ? classes.ownerBubble : undefined}>
        <ConversationMarkdown text={text} />
      </div>
    </article>
  );
}

export function WorkSessionView(props: WorkSessionViewProps) {
  const state = useWorkSessionView(props);
  const { onUnsupported } = props;
  useEffect(() => {
    if (state.unsupported) onUnsupported?.();
  }, [onUnsupported, state.unsupported]);
  if (state.unsupported) return null;
  return (
    <WorkSessionScreen
      {...state}
      agent={props.agent}
      executionHost={
        props.localMac ? state.copy.localMac : state.copy.agentComputer
      }
    />
  );
}

export function WorkSessionScreen({
  agent,
  copy,
  items,
  current,
  before,
  message,
  error,
  readFailure,
  busy,
  resend,
  setMessage,
  setResend,
  reload,
  confirmResend,
  send,
  stop,
  resendInstruction,
  executionHost,
}: ReturnType<typeof useWorkSessionView> & {
  agent: WorkSessionViewProps["agent"];
  executionHost: string;
}) {
  const canSend = current?.canInstruct && message.trim().length > 0;
  const showStop = current?.canStop && !canSend;
  const livePlan =
    current?.state === "RUNNING"
      ? items
          ?.filter(
            (item) =>
              item.kind === "PLAN" &&
              item.fields.some((field) => field.name === "TOOL_OUTPUT"),
          )
          .at(-1)
      : undefined;
  const edge = useRef<HTMLDivElement>(null);
  const opened = useRef(false);
  const earlier = useRef<
    { cursor: bigint; row: Element; top: number } | undefined
  >(undefined);
  useLayoutEffect(() => {
    const viewport = edge.current?.closest<HTMLElement>(
      "[data-sheet-viewport]",
    );
    if (!items || !viewport) return;
    if (!opened.current) {
      viewport.scrollTop = viewport.scrollHeight;
      opened.current = true;
    } else if (
      earlier.current &&
      (before !== earlier.current.cursor || readFailure)
    ) {
      const { row, top } = earlier.current;
      if (!readFailure && viewport.scrollTop <= 64)
        viewport.scrollTop += row.getBoundingClientRect().top - top;
      earlier.current = undefined;
    }
  }, [before, readFailure, items]);
  useEffect(() => {
    const marker = edge.current;
    const viewport = marker?.closest<HTMLElement>("[data-sheet-viewport]");
    if (!marker || !viewport || !items?.length || before == null || readFailure)
      return;
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (!entry?.isIntersecting || earlier.current) return;
        const row = marker.nextElementSibling?.firstElementChild;
        if (!row) return;
        earlier.current = {
          cursor: before,
          row,
          top: row.getBoundingClientRect().top,
        };
        reload(before);
      },
      { root: viewport, rootMargin: "64px 0px 0px" },
    );
    observer.observe(marker);
    return () => observer.disconnect();
  }, [before, readFailure, items, reload]);
  return (
    <Stack gap="md">
      {current && (
        <Group wrap="nowrap" justify="space-between" className={classes.header}>
          <Stack gap={3}>
            <Text component="h2" fw={600}>
              {current.title}
            </Text>
            <Text size="sm" c="dimmed">
              Codex ·{" "}
              {current.awaitingApproval
                ? copy.approval
                : (current.queueReason && copy.queue[current.queueReason]) ||
                  copy.state[current.state]}
            </Text>
            <Text size="xs" c="dimmed">
              {executionHost}
            </Text>
          </Stack>
        </Group>
      )}
      {!items && !readFailure && <LoadingFeedback message={copy.loading} />}
      {readFailure && (
        <RetryNotice
          message={copy.loadError}
          retryLabel={copy.reload}
          onRetry={() => reload(readFailure.cursor)}
        />
      )}
      {error && <Alert role="alert">{error}</Alert>}
      <div ref={edge} aria-hidden="true" style={{ height: 1 }} />
      <Stack gap="md" aria-label={copy.session}>
        {items
          ?.filter((item) => item.ordinal !== livePlan?.ordinal)
          .map((item) => (
            <div key={item.ordinal.toString()}>
              <ItemBody item={item} copy={copy} agent={agent} />
              {item.resendInstructionId && (
                <Button
                  variant="default"
                  size="compact-sm"
                  disabled={busy}
                  onClick={() => confirmResend(item)}
                >
                  {copy.resend}
                </Button>
              )}
            </div>
          ))}
      </Stack>
      {current && copy.terminalReason[current.state] && (
        <Text size="sm" c="dimmed">
          {copy.terminalReason[current.state]}
        </Text>
      )}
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
      {(current?.canInstruct || current?.canStop) && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (canSend) void send();
          }}
          className={classes.compose}
        >
          {livePlan && <ItemBody item={livePlan} copy={copy} agent={agent} />}
          {current.canInstruct && (
            <Textarea
              label={
                current.state === "FAILED" ||
                current.state === "FINISHED" ||
                current.state === "STOPPED"
                  ? copy.resumeInput
                  : copy.input
              }
              value={message}
              onChange={(event) => setMessage(event.currentTarget.value)}
              onKeyDown={(event) => {
                if (
                  event.key !== "Enter" ||
                  event.shiftKey ||
                  event.nativeEvent.isComposing ||
                  event.keyCode === 229
                )
                  return;
                event.preventDefault();
                if (canSend && !busy) void send();
              }}
              autosize
              minRows={2}
              maxRows={5}
            />
          )}
          {showStop ? (
            <ActionIcon
              type="button"
              variant="default"
              size="2.75rem"
              aria-label={copy.stop}
              loading={busy}
              onClick={() => void stop()}
            >
              <ChatIcon name="stop" />
            </ActionIcon>
          ) : (
            <ActionIcon
              type="submit"
              size="2.75rem"
              loading={busy}
              disabled={!canSend}
              aria-label={copy.send}
            >
              <ChatIcon name="arrow" />
            </ActionIcon>
          )}
        </form>
      )}
    </Stack>
  );
}
