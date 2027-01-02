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
import type { ReactNode } from "react";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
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
  expanded,
  canExpand,
  reading,
  failed,
  onExpand,
}: {
  item: WorkSessionTimelineItem;
  copy: Copy;
  expanded?: WorkSessionTimelineItem["fields"];
  canExpand: boolean;
  reading: boolean;
  failed: boolean;
  onExpand: () => void;
}) {
  return (
    <>
      <ItemBody
        item={expanded ? { ...item, fields: expanded } : item}
        copy={copy}
      />
      {canExpand && (
        <Button
          variant="default"
          size="compact-sm"
          loading={reading}
          onClick={onExpand}
        >
          {failed ? copy.reload : copy.fullItem}
        </Button>
      )}
    </>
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
  return <WorkSessionScreen {...state} approvals={approvals} />;
}

export function WorkSessionScreen({
  copy,
  onBack,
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
  expandItem,
  approvals,
}: ReturnType<typeof useWorkSessionView> & { approvals?: ReactNode }) {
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
        {items?.map(({ item, expanded, canExpand, reading, failed }) => (
          <div key={item.ordinal.toString()}>
            <SessionItem
              item={item}
              copy={copy}
              expanded={expanded}
              canExpand={canExpand}
              reading={reading}
              failed={failed}
              onExpand={() => void expandItem(item)}
            />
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
