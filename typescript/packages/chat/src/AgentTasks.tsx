"use client";

import { Alert, Button, Group, Modal, Stack, Text, Title } from "@mantine/core";
import { useDocumentVisibility } from "@mantine/hooks";
import {
  AgentTaskAttention,
  AgentTaskDocumentField,
  AgentTaskExecutionState,
  AgentTaskReviewOutcome,
  AgentTaskState,
} from "@chapchoo/rpc-client/wire/computers";
import { useEffect, useRef, useState } from "react";
import { LoadingFeedback } from "@chapchoo/ui/Feedback";
import { affects, useChanges } from "./changes";
import { readTaskDocument } from "./agentTaskClient";
import { ConversationMarkdown } from "./components/ConversationMarkdown";
import type {
  AgentTaskActivity,
  AgentTaskChange,
  AgentTaskPage,
} from "@chapchoo/rpc-client/wire/computers";
import type { ReactElement } from "react";
import type { AgentTaskClient, AgentTaskSnapshot } from "./agentTaskClient";

type TaskData =
  | { kind: "list"; page: AgentTaskPage }
  | { kind: "detail"; snapshot: AgentTaskSnapshot };

export type TaskChatFocus = {
  taskId: string;
  title: string;
  reportId?: string;
  history?: boolean;
};
type Edit = "pause" | "resume" | "complete" | "reopen" | "delete";

interface AgentTasksProps {
  agentId: string;
  client: AgentTaskClient;
  locale: string;
  timeZone: string;
  selected?: string;
  initial?: TaskData;
  update?: number;
  select: (taskId?: string) => void;
  openChat: (context: TaskChatFocus) => void;
  openAgentChat: () => void;
  formatError?: (error: unknown) => string;
  rejected?: (error: unknown) => boolean;
}

const en = {
  tasks: "Tasks",
  empty: "No tasks yet",
  loading: "Loading tasks…",
  retry: "Try again",
  loadError: "Could not load the task.",
  actionError: "Could not update the task.",
  more: "Show more",
  back: "All tasks for this agent",
  active: "Active",
  paused: "Paused",
  completed: "Completed",
  due: "Due",
  resumes: "Resumes",
  next: "Next",
  pending: "Pending",
  schedule: "Schedule",
  activity: "Recent activity",
  document: "Working document",
  handover: "Handover",
  checked: "Last checked",
  reviewError: "The latest review couldn’t run.",
  openChat: "Discuss in chat",
  fullHistory: "Full history",
  report: "Open report",
  noRuns: "No runs yet",
  pause: "Pause",
  resume: "Resume",
  complete: "Complete",
  reopen: "Reopen",
  delete: "Delete task",
  cancel: "Cancel",
  close: "Close",
  changed: "This task changed. Review its current details before continuing.",
  approval: "Review approval in chat",
  reconnect: "Open chat to reconnect",
  run: "Run once",
  stop: "Stop run",
  queued: "Queued",
  running: "Running",
  succeeded: "Succeeded",
  failed: "Failed",
  cancelled: "Stopped",
  skipped: "Skipped",
  calendar: "Choose a valid schedule time in chat.",
  deleteCopy:
    "This deletes the task, its documents and its activity. Existing chat messages stay in the conversation.",
  deleteBusy: "This also stops the task’s queued and active runs.",
  completeCopy:
    "Completing this task stops its outstanding runs and future schedules.",
};

const ko: typeof en = {
  tasks: "작업",
  empty: "아직 작업이 없습니다",
  loading: "작업을 불러오는 중…",
  retry: "다시 시도",
  loadError: "작업을 불러오지 못했습니다.",
  actionError: "작업을 변경하지 못했습니다.",
  more: "더 보기",
  back: "이 에이전트의 작업",
  active: "진행 중",
  paused: "일시 정지",
  completed: "완료",
  due: "기한",
  resumes: "재개 예정",
  next: "다음",
  pending: "대기 중",
  schedule: "일정",
  activity: "최근 실행",
  document: "작업 문서",
  handover: "인수인계",
  checked: "마지막 확인",
  reviewError: "최근 작업 검토를 실행하지 못했습니다.",
  openChat: "채팅에서 이야기하기",
  fullHistory: "전체 기록",
  report: "보고 열기",
  noRuns: "아직 실행 기록이 없습니다",
  pause: "일시 정지",
  resume: "재개",
  complete: "완료 처리",
  reopen: "다시 열기",
  delete: "작업 삭제",
  cancel: "취소",
  close: "닫기",
  changed: "작업이 변경됐습니다. 현재 내용을 확인한 뒤 다시 시도해 주세요.",
  approval: "채팅에서 승인 확인",
  reconnect: "채팅에서 다시 연결",
  run: "한 번 실행",
  stop: "실행 중지",
  queued: "실행 대기",
  running: "실행 중",
  succeeded: "성공",
  failed: "실패",
  cancelled: "중지됨",
  skipped: "건너뜀",
  calendar: "채팅에서 실행 시각을 다시 정해 주세요.",
  deleteCopy:
    "작업과 문서, 실행 기록을 삭제합니다. 기존 대화 메시지는 남습니다.",
  deleteBusy: "대기 중이거나 실행 중인 작업도 중지합니다.",
  completeCopy:
    "이 작업을 완료하면 대기·실행 중인 작업과 이후 일정을 중지합니다.",
};

type LoadState =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "ready"; data: TaskData };

export function AgentTasks(props: AgentTasksProps): ReactElement {
  return (
    <TaskScreen
      key={JSON.stringify([props.agentId, props.selected])}
      {...props}
    />
  );
}

function useTaskScreen({
  agentId,
  selected,
  initial,
  locale,
  timeZone,
  client,
  update,
  select,
  openChat,
  openAgentChat,
  formatError,
  rejected,
}: AgentTasksProps) {
  const copy = locale.startsWith("ko") ? ko : en;
  const [load, setLoad] = useState<LoadState>(
    initial ? { kind: "ready", data: initial } : { kind: "loading" },
  );
  const [notice, setNotice] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<{
    edit: "complete" | "delete";
    revision: bigint;
  }>();
  const [document, setDocument] = useState<{
    label: string;
    text: string;
    revision: bigint;
  }>();
  const [refresh, setRefresh] = useState(0);
  const sequence = useRef(0);
  const pendingCommands = useRef(new Map<string, string>());
  const reload = (): void => setRefresh((value) => value + 1);
  const visibility = useDocumentVisibility();
  const changes = useChanges();
  useEffect(
    () =>
      changes?.observe((change) => {
        if (affects(change, agentId)) setRefresh((value) => value + 1);
      }),
    [agentId, changes],
  );
  const time = (value: bigint, zone = timeZone): string => {
    try {
      return new Intl.DateTimeFormat(locale, {
        dateStyle: "medium",
        timeStyle: "short",
        timeZone: zone,
      }).format(Number(value));
    } catch (error) {
      if (error instanceof RangeError) return "";
      throw error;
    }
  };

  useEffect(() => {
    if (visibility === "hidden") return;
    const turn = ++sequence.current;
    const read = async (): Promise<TaskData> => {
      if (!selected)
        return {
          kind: "list",
          page: await client.list({ agentId, limit: 30 }),
        };
      const task = { agentId, taskId: selected };
      const [detail, activity] = await Promise.all([
        client.get(task),
        client.activity({ task, limit: 5 }),
      ]);
      return { kind: "detail", snapshot: { detail, activity } };
    };
    void read().then(
      (data) => {
        if (sequence.current === turn) setLoad({ kind: "ready", data });
      },
      (error: unknown) => {
        if (sequence.current === turn)
          setLoad({
            kind: "error",
            message: formatError?.(error) ?? copy.loadError,
          });
      },
    );
    return (): void => {
      sequence.current++;
    };
  }, [
    agentId,
    client,
    copy.loadError,
    formatError,
    refresh,
    selected,
    update,
    visibility,
  ]);

  async function operation(effect: () => Promise<void>): Promise<void> {
    if (busy) return;
    setBusy(true);
    setNotice(undefined);
    try {
      await effect();
    } catch (error) {
      setNotice(formatError?.(error) ?? copy.actionError);
    } finally {
      setBusy(false);
    }
  }

  const change = (
    edit: Edit,
    summary: NonNullable<AgentTaskSnapshot["detail"]["summary"]>,
    expectedRevision = summary.revision,
  ): void => {
    const task = { agentId, taskId: summary.taskId };
    const choices: Record<Edit, Partial<AgentTaskChange>> = {
      pause: { pause: {} },
      resume: { resume: {} },
      complete: { complete: {} },
      reopen: { reopen: {} },
      delete: { confirmDelete: {} },
    };
    void operation(async () => {
      await client.change({
        task,
        requestId: crypto.randomUUID(),
        expectedRevision,
        ...choices[edit],
      });
      setConfirm(undefined);
      if (edit === "delete") select();
      else reload();
    });
  };
  const execute = (
    summary: NonNullable<AgentTaskSnapshot["detail"]["summary"]>,
    runId?: string,
  ): void => {
    void operation(async () => {
      const key = runId ?? `run:${summary.revision}`;
      const requests = pendingCommands.current;
      const requestId = requests.get(key) ?? crypto.randomUUID();
      requests.set(key, requestId);
      try {
        await client.execute({
          task: { agentId, taskId: summary.taskId },
          requestId,
          stopRunId: runId,
          runOnceRevision: runId ? undefined : summary.revision,
        });
        requests.delete(key);
        reload();
      } catch (error) {
        if (rejected?.(error)) requests.delete(key);
        throw error;
      }
    });
  };
  const showDocument = (
    summary: NonNullable<AgentTaskSnapshot["detail"]["summary"]>,
    field: AgentTaskDocumentField,
    label: string,
  ): void => {
    void operation(async () => {
      const text = await readTaskDocument(
        client,
        { agentId, taskId: summary.taskId },
        summary.revision,
        field,
      );
      setDocument({ label, text, revision: summary.revision });
    });
  };

  function appendTasks(): void {
    if (load.kind !== "ready" || load.data.kind !== "list") return;
    const { page } = load.data;
    if (!page.nextCursor) return;
    void operation(async () => {
      const next = await client.list({
        agentId,
        before: page.nextCursor,
        limit: 30,
      });
      setLoad((current) => {
        if (
          current.kind !== "ready" ||
          current.data.kind !== "list" ||
          current.data.page.nextCursor !== page.nextCursor
        )
          return current;
        return {
          kind: "ready",
          data: {
            kind: "list",
            page: {
              ...next,
              attention: current.data.page.attention,
              tasks: [...current.data.page.tasks, ...next.tasks],
            },
          },
        };
      });
    });
  }

  function appendActivity(): void {
    if (load.kind !== "ready" || load.data.kind !== "detail") return;
    const { detail, activity } = load.data.snapshot;
    if (!selected || !activity.nextCursor) return;
    void operation(async () => {
      const next = await client.activity({
        task: { agentId, taskId: selected },
        before: activity.nextCursor,
        limit: 5,
      });
      setLoad((current) => {
        if (current.kind !== "ready" || current.data.kind !== "detail")
          return current;
        const snapshot = current.data.snapshot;
        if (
          snapshot.detail.summary?.revision !== detail.summary?.revision ||
          snapshot.activity.nextCursor !== activity.nextCursor
        )
          return current;
        return {
          kind: "ready",
          data: {
            kind: "detail",
            snapshot: {
              detail: snapshot.detail,
              activity: {
                ...snapshot.activity,
                executions: [
                  ...snapshot.activity.executions,
                  ...next.executions,
                ],
                nextCursor: next.nextCursor,
              },
            },
          },
        };
      });
    });
  }

  return {
    copy,
    load,
    notice,
    busy,
    confirm,
    document,
    time,
    selected,
    select,
    openChat,
    openAgentChat,
    setConfirm,
    dismissDocument: () => setDocument(undefined),
    reload,
    appendTasks,
    appendActivity,
    change,
    execute,
    showDocument,
  };
}

function TaskScreen(props: AgentTasksProps): ReactElement {
  return <TaskPresentation {...useTaskScreen(props)} />;
}

function TaskPresentation({
  copy,
  load,
  notice,
  busy,
  confirm,
  document,
  time,
  selected,
  select,
  openChat,
  openAgentChat,
  setConfirm,
  dismissDocument,
  reload,
  appendTasks,
  appendActivity,
  change,
  execute,
  showDocument,
}: ReturnType<typeof useTaskScreen>): ReactElement {
  if (load.kind === "loading")
    return <LoadingFeedback message={copy.loading} />;
  if (load.kind === "error")
    return (
      <Stack align="start">
        {selected && (
          <Button variant="subtle" onClick={() => select()}>
            {copy.back}
          </Button>
        )}
        <Alert role="alert">{load.message}</Alert>
        <Button variant="default" onClick={reload}>
          {copy.retry}
        </Button>
      </Stack>
    );

  const data = load.data;
  const states = {
    [AgentTaskState.AGENT_TASK_STATE_UNSPECIFIED]: "",
    [AgentTaskState.UNRECOGNIZED]: "",
    [AgentTaskState.AGENT_TASK_STATE_ACTIVE]: copy.active,
    [AgentTaskState.AGENT_TASK_STATE_PAUSED]: copy.paused,
    [AgentTaskState.AGENT_TASK_STATE_COMPLETED]: copy.completed,
  };
  if (data.kind === "list") {
    const { page } = data;
    const attention =
      page.attention === AgentTaskAttention.AGENT_TASK_ATTENTION_APPROVAL
        ? copy.approval
        : page.attention === AgentTaskAttention.AGENT_TASK_ATTENTION_CONNECTION
          ? copy.reconnect
          : null;
    return (
      <Stack gap="lg">
        <Title order={2}>{copy.tasks}</Title>
        {attention && (
          <Button
            variant="light"
            onClick={openAgentChat}
            style={{ alignSelf: "start" }}
          >
            {attention}
          </Button>
        )}
        {page.tasks.length ? (
          <Stack gap="xs">
            {page.tasks.map((task) => (
              <Button
                key={task.taskId}
                variant="default"
                onClick={() => select(task.taskId)}
                styles={{ inner: { justifyContent: "space-between" } }}
                rightSection={
                  <Text size="xs" c="dimmed">
                    {states[task.state]}
                    {task.dueAtMs !== undefined && ` · ${time(task.dueAtMs)}`}
                    {task.resumeAtMs !== undefined &&
                      ` · ${time(task.resumeAtMs)}`}
                  </Text>
                }
              >
                {task.title}
              </Button>
            ))}
          </Stack>
        ) : (
          <Text c="dimmed">{copy.empty}</Text>
        )}
        {notice && <Alert role="alert">{notice}</Alert>}
        {page.nextCursor && (
          <Button variant="subtle" loading={busy} onClick={appendTasks}>
            {copy.more}
          </Button>
        )}
      </Stack>
    );
  }

  const { detail, activity } = data.snapshot;
  const summary = detail.summary;
  if (!summary) return <Alert role="alert">{copy.loadError}</Alert>;
  const ready = summary.state === AgentTaskState.AGENT_TASK_STATE_ACTIVE;
  const paused = summary.state === AgentTaskState.AGENT_TASK_STATE_PAUSED;
  const canStop = (run: AgentTaskActivity["executions"][number]): boolean =>
    run.state === AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_QUEUED ||
    run.state === AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_RUNNING;
  const runStates = {
    [AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_UNSPECIFIED]: "",
    [AgentTaskExecutionState.UNRECOGNIZED]: "",
    [AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_QUEUED]: copy.queued,
    [AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_RUNNING]: copy.running,
    [AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_SUCCEEDED]:
      copy.succeeded,
    [AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_FAILED]: copy.failed,
    [AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_CANCELLED]:
      copy.cancelled,
    [AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_SKIPPED]: copy.skipped,
  };

  const focus = (reportId?: string): void =>
    openChat({ taskId: summary.taskId, title: summary.title, reportId });

  return (
    <Stack gap="lg">
      <Button
        variant="subtle"
        style={{ alignSelf: "start" }}
        onClick={() => select()}
      >
        {copy.back}
      </Button>
      <Stack gap="xs">
        <Title order={2}>{summary.title}</Title>
        <Text size="sm" c="dimmed">
          {states[summary.state]}
        </Text>
        <Text style={{ whiteSpace: "pre-wrap" }}>{detail.instruction}</Text>
        {summary.dueAtMs !== undefined && (
          <Text size="sm">
            {copy.due} · {time(summary.dueAtMs)}
          </Text>
        )}
        {summary.resumeAtMs !== undefined && (
          <Text size="sm">
            {copy.resumes} · {time(summary.resumeAtMs)}
          </Text>
        )}
        {activity.lastCheckedAtMs !== undefined && (
          <Text size="sm" c="dimmed">
            {copy.checked} · {time(activity.lastCheckedAtMs)}
          </Text>
        )}
        {activity.review?.outcome ===
          AgentTaskReviewOutcome.AGENT_TASK_REVIEW_OUTCOME_FAILED && (
          <Text size="sm" c="dimmed">
            {copy.reviewError}
          </Text>
        )}
      </Stack>
      <Group>
        <Button onClick={() => focus()}>{copy.openChat}</Button>
        {activity.canRunOnce && (
          <Button
            variant="default"
            disabled={busy}
            onClick={() => execute(summary)}
          >
            {copy.run}
          </Button>
        )}
        {ready && (
          <Button
            variant="default"
            disabled={busy}
            onClick={() => change("pause", summary)}
          >
            {copy.pause}
          </Button>
        )}
        {paused && (
          <Button
            variant="default"
            disabled={busy}
            onClick={() => change("resume", summary)}
          >
            {copy.resume}
          </Button>
        )}
        {(ready || paused) && (
          <Button
            variant="subtle"
            disabled={busy}
            onClick={() =>
              setConfirm({ edit: "complete", revision: summary.revision })
            }
          >
            {copy.complete}
          </Button>
        )}
        {summary.state === AgentTaskState.AGENT_TASK_STATE_COMPLETED && (
          <Button
            variant="default"
            disabled={busy}
            onClick={() => change("reopen", summary)}
          >
            {copy.reopen}
          </Button>
        )}
      </Group>
      <Group>
        {detail.hasWorkingDocument && (
          <Button
            variant="subtle"
            disabled={busy}
            onClick={() =>
              showDocument(
                summary,
                AgentTaskDocumentField.AGENT_TASK_DOCUMENT_FIELD_WORKING_DOCUMENT,
                copy.document,
              )
            }
          >
            {copy.document}
          </Button>
        )}
        {detail.hasHandover && (
          <Button
            variant="subtle"
            disabled={busy}
            onClick={() =>
              showDocument(
                summary,
                AgentTaskDocumentField.AGENT_TASK_DOCUMENT_FIELD_HANDOVER,
                copy.handover,
              )
            }
          >
            {copy.handover}
          </Button>
        )}
      </Group>
      {activity.schedules.length > 0 && (
        <Stack gap="xs">
          <Title order={3}>{copy.schedule}</Title>
          {activity.schedules.map((schedule) => (
            <Stack key={schedule.scheduleId} gap={0}>
              {schedule.nextAtMs !== undefined && (
                <Text size="sm">
                  {copy.next} · {time(schedule.nextAtMs, schedule.timeZone)} ·{" "}
                  {schedule.timeZone}
                </Text>
              )}
              {schedule.pendingAtMs !== undefined && (
                <Text size="sm">
                  {copy.pending} ·{" "}
                  {time(schedule.pendingAtMs, schedule.timeZone)} ·{" "}
                  {schedule.timeZone}
                </Text>
              )}
              {schedule.calendarNeedsResolution && (
                <Text size="sm">{copy.calendar}</Text>
              )}
            </Stack>
          ))}
        </Stack>
      )}
      <Stack gap="xs">
        <Group justify="space-between">
          <Title order={3}>{copy.activity}</Title>
          {activity.conversationId && (
            <Button
              variant="subtle"
              size="compact-sm"
              onClick={() =>
                openChat({
                  taskId: summary.taskId,
                  title: summary.title,
                  history: true,
                })
              }
            >
              {copy.fullHistory}
            </Button>
          )}
        </Group>
        {!activity.executions.length && (
          <Text size="sm" c="dimmed">
            {copy.noRuns}
          </Text>
        )}
        {activity.executions.map((run) => (
          <Stack key={run.runId} gap={0}>
            <Group justify="space-between">
              <Text size="sm">
                {time(run.dueAtMs)} · {runStates[run.state]}
              </Text>
              {canStop(run) && (
                <Button
                  variant="subtle"
                  size="compact-sm"
                  disabled={busy}
                  onClick={() => execute(summary, run.runId)}
                >
                  {copy.stop}
                </Button>
              )}
              {run.reportMessageId && activity.conversationId && (
                <Button
                  variant="subtle"
                  size="compact-sm"
                  onClick={() => focus(run.reportMessageId)}
                >
                  {copy.report}
                </Button>
              )}
            </Group>
            {run.evidence && (
              <Text size="sm" c="dimmed">
                {run.evidence}
              </Text>
            )}
          </Stack>
        ))}
        {activity.nextCursor && (
          <Button variant="subtle" loading={busy} onClick={appendActivity}>
            {copy.more}
          </Button>
        )}
      </Stack>
      {notice && !confirm && <Alert role="alert">{notice}</Alert>}
      <Button
        color="red"
        variant="subtle"
        style={{ alignSelf: "start" }}
        disabled={busy}
        onClick={() =>
          setConfirm({ edit: "delete", revision: summary.revision })
        }
      >
        {copy.delete}
      </Button>
      <Modal
        opened={confirm !== undefined}
        title={confirm ? copy[confirm.edit] : undefined}
        closeButtonProps={{ "aria-label": copy.close }}
        onClose={() => {
          if (!busy) setConfirm(undefined);
        }}
        centered
      >
        {confirm && (
          <Stack>
            <Text>
              {confirm.edit === "delete" ? copy.deleteCopy : copy.completeCopy}
            </Text>
            {confirm.edit === "delete" && activity.executions.some(canStop) && (
              <Text>{copy.deleteBusy}</Text>
            )}
            {summary.revision !== confirm.revision && (
              <Alert role="alert">{copy.changed}</Alert>
            )}
            {notice && <Alert role="alert">{notice}</Alert>}
            <Group justify="flex-end">
              <Button
                variant="default"
                disabled={busy}
                onClick={() => setConfirm(undefined)}
              >
                {copy.cancel}
              </Button>
              <Button
                color={confirm.edit === "delete" ? "red" : undefined}
                loading={busy}
                disabled={summary.revision !== confirm.revision}
                onClick={() => change(confirm.edit, summary, confirm.revision)}
              >
                {copy[confirm.edit]}
              </Button>
            </Group>
          </Stack>
        )}
      </Modal>
      <Modal
        opened={document?.revision === summary.revision}
        title={document?.label}
        closeButtonProps={{ "aria-label": copy.close }}
        onClose={dismissDocument}
        size="lg"
      >
        {document?.text !== undefined && (
          <ConversationMarkdown text={document.text} />
        )}
      </Modal>
    </Stack>
  );
}
