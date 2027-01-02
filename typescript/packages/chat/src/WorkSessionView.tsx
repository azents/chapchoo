"use client";

import {
  ActionIcon,
  Alert,
  Button,
  Group,
  Menu,
  Modal,
  Stack,
  Text,
  Textarea,
} from "@mantine/core";
import type { ReactNode } from "react";
import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import { LoadingFeedback, RetryNotice } from "@chapchoo/ui/Feedback";
import { ConversationMarkdown } from "./components/ConversationMarkdown";
import type { WorkSessionTimelineItem } from "@chapchoo/rpc-client/wire/computers";
import { useWorkSessionView } from "./containers/useWorkSessionView";
import type {
  WorkSessionViewCopy as Copy,
  WorkSessionViewProps,
} from "./containers/useWorkSessionView";
import { WorkSessionApprovals } from "./WorkSessionApprovals";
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
  const { scope, client, locale } = props;
  const approvals = scope.task && (
    <WorkSessionApprovals
      client={client}
      agentId={scope.task.agentId}
      sessionId={scope.sessionId}
      locale={locale}
    />
  );
  return (
    <WorkSessionScreen {...state} agent={props.agent} approvals={approvals} />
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
  busy,
  confirmAll,
  resend,
  setMessage,
  setConfirmAll,
  setResend,
  reload,
  confirmResend,
  send,
  stop,
  resendInstruction,
  approvals,
}: ReturnType<typeof useWorkSessionView> & {
  agent: WorkSessionViewProps["agent"];
  approvals?: ReactNode;
}) {
  return (
    <Stack gap="md">
      <Group wrap="nowrap" justify="space-between">
        <Stack gap={3}>
          <Text component="h2" fw={600}>
            {current.title}
          </Text>
          <Text size="sm" c="dimmed">
            Codex ·{" "}
            {current.awaitingApproval
              ? copy.approval
              : copy.state[current.state]}
          </Text>
        </Stack>
        <Menu position="bottom-end">
          <Menu.Target>
            <ActionIcon
              variant="default"
              aria-label={copy.actions}
              disabled={busy}
              size="2.75rem"
            >
              <span aria-hidden="true">⋯</span>
            </ActionIcon>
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
      {!items && !error && <LoadingFeedback message={copy.loading} />}
      {!items && error && (
        <RetryNotice
          message={error}
          retryLabel={copy.reload}
          onRetry={() => reload()}
        />
      )}
      {items && error && <Alert role="alert">{error}</Alert>}
      {before != null && (
        <Button variant="default" onClick={() => reload(before)}>
          {copy.more}
        </Button>
      )}
      <Stack gap="md" aria-label={copy.session}>
        {items?.map((item) => (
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
      {approvals}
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
          onSubmit={(event) => {
            event.preventDefault();
            void send();
          }}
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
