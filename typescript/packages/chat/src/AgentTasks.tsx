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
} from "@mantine/core";
import { useDocumentVisibility } from "@mantine/hooks";
import {
  AgentTaskAttention,
  AgentTaskDocumentField,
  AgentTaskExecutionState,
  AgentTaskReviewOutcome,
  AgentTaskRecurrence as Recurrence,
  AgentTaskState,
} from "@chapchoo/rpc-client/wire/computers";
import { useEffect, useRef, useState } from "react";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import classes from "./AgentTasks.module.css";
import { LoadingFeedback, RetryNotice } from "@chapchoo/ui/Feedback";
import { affects, useChanges } from "./changes";
import { readTaskDocument } from "./agentTaskClient";
import { ConversationMarkdown } from "./components/ConversationMarkdown";
import type {
  AgentTaskActivity,
  AgentTaskChange,
  AgentTaskPage,
  AgentTaskSummary,
  AgentTaskSchedule,
} from "@chapchoo/rpc-client/wire/computers";
import type { ReactElement } from "react";
import type { AgentTaskClient, AgentTaskSnapshot } from "./agentTaskClient";

type TaskData =
  | { kind: "list"; page: AgentTaskPage }
  | { kind: "detail"; snapshot: AgentTaskSnapshot; working?: string };

export type TaskChatFocus = {
  taskId: string;
  title: string;
  reportId?: string;
  history?: boolean;
};
type Edit = "pause" | "resume" | "complete" | "reopen" | "delete";

export type TaskRoute =
  | { page: "preview" | "list" }
  | { page: "detail"; id: string; from: "preview" | "list" };
export interface TaskSheet {
  route: TaskRoute;
  navigate: (route: TaskRoute) => void;
  client: AgentTaskClient;
  timeZone: string;
  update?: number;
  formatError?: (error: unknown) => string;
  rejected?: (error: unknown) => boolean;
  openChat: (context?: TaskChatFocus) => void;
}

interface AgentTasksProps {
  agentId: string;
  client: AgentTaskClient;
  locale: string;
  timeZone: string;
  selected?: string;
  preview: boolean;
  showAll: () => void;
  update?: number;
  select: (taskId?: string) => void;
  openChat: (context: TaskChatFocus) => void;
  openAgentChat: () => void;
  formatError?: (error: unknown) => string;
  rejected?: (error: unknown) => boolean;
}

const en = {
  tasks: "Task list",
  detail: "Task details",
  viewAll: "View all",
  chat: "Go to chat",
  hide: "Hide handover",
  actions: "More actions",
  once: "Once",
  daily: "Daily",
  weekly: "Weekly",
  weekdays: "Weekdays",
  monthly: "Monthly",
  lastDay: "Last day of the month",
  interval: "Every {n} seconds",
  reminder: "Reminder",
  scheduled: "Scheduled run",
  past: "Completed tasks ({n})",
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
  activity: "Activity",
  handover: "View handover",
  checked: "Last checked",
  reviewError: "The latest review couldn’t run.",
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
  tasks: "작업 목록",
  detail: "작업 상세",
  viewAll: "전체 보기",
  chat: "대화로 이동",
  hide: "인수인계 접기",
  actions: "더 보기",
  once: "한 번",
  daily: "매일",
  weekly: "매주",
  weekdays: "평일마다",
  monthly: "매월",
  lastDay: "매월 마지막 날",
  interval: "{n}초마다",
  reminder: "알림",
  scheduled: "예약 실행",
  past: "완료한 작업 {n}개",
  empty: "아직 작업이 없어요.",
  loading: "작업을 불러오는 중…",
  retry: "다시 시도",
  loadError: "작업을 불러오지 못했습니다.",
  actionError: "작업을 변경하지 못했습니다.",
  more: "더 보기",
  back: "이 에이전트의 작업",
  active: "진행 중",
  paused: "일시정지",
  completed: "완료",
  due: "기한",
  resumes: "재개 예정",
  next: "다음",
  pending: "대기 중",
  schedule: "일정",
  activity: "활동 기록",
  handover: "인수인계 보기",
  checked: "마지막 확인",
  reviewError: "최근 작업 검토를 실행하지 못했습니다.",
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
  run: "지금 실행",
  stop: "이번 실행 중지",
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

export function taskCopy(locale: string): typeof en {
  return locale.startsWith("ko") ? ko : en;
}

export function AgentTasks({
  sheet,
  agentId,
  locale,
}: {
  sheet: TaskSheet;
  agentId: string;
  locale: string;
}): ReactElement {
  const { route, navigate, openChat, ...rest } = sheet;
  const selected = route.page === "detail" ? route.id : undefined;
  const from = route.page === "detail" ? route.from : route.page;
  const props: AgentTasksProps = {
    ...rest,
    agentId,
    locale,
    selected,
    preview: route.page === "preview",
    showAll: () => navigate({ page: "list" }),
    select: (id) =>
      navigate(id ? { page: "detail", id, from } : { page: from }),
    openChat,
    openAgentChat: () => openChat(),
  };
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
  preview,
  showAll,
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
  const copy = taskCopy(locale);
  const [past, togglePast] = useState(false);
  const [expanded, expand] = useState(false);
  const [load, setLoad] = useState<LoadState>({ kind: "loading" });
  const [notice, setNotice] = useState<{
    message: string;
    handoverRevision?: bigint;
  }>();
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<{
    edit: "complete" | "delete";
    revision: bigint;
  }>();
  const [document, setDocument] = useState<{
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
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",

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
          page: await client.list({ agentId, limit: preview ? 2 : 30 }),
        };
      const task = { agentId, taskId: selected };
      const [detail, activity] = await Promise.all([
        client.get(task),
        client.activity({ task, limit: 5 }),
      ]);
      const working =
        detail.hasWorkingDocument && detail.summary
          ? await readTaskDocument(
              client,
              task,
              detail.summary.revision,
              AgentTaskDocumentField.AGENT_TASK_DOCUMENT_FIELD_WORKING_DOCUMENT,
            )
          : undefined;
      return { kind: "detail", snapshot: { detail, activity }, working };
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
    preview,
    selected,
    update,
    visibility,
  ]);

  async function operation(
    effect: () => Promise<void>,
    handoverRevision?: bigint,
  ): Promise<void> {
    if (busy) return;
    setBusy(true);
    setNotice(undefined);
    try {
      await effect();
    } catch (error) {
      setNotice({
        message: formatError?.(error) ?? copy.actionError,
        handoverRevision,
      });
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
  const showHandover = (
    summary: NonNullable<AgentTaskSnapshot["detail"]["summary"]>,
  ): void => {
    void operation(async () => {
      const text = await readTaskDocument(
        client,
        { agentId, taskId: summary.taskId },
        summary.revision,
        AgentTaskDocumentField.AGENT_TASK_DOCUMENT_FIELD_HANDOVER,
      );
      setDocument({ text, revision: summary.revision });
    }, summary.revision);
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
              tasks: Array.from(
                new Map(
                  [...current.data.page.tasks, ...next.tasks].map((item) => [
                    item.taskId,
                    item,
                  ]),
                ).values(),
              ),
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
            ...current.data,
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
    preview,
    showAll,
    past,
    togglePast,
    expanded,
    expand,
    locale,
    reload,
    appendTasks,
    appendActivity,
    change,
    execute,
    showHandover,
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
  select,
  openChat,
  openAgentChat,
  setConfirm,
  preview,
  showAll,
  past,
  togglePast,
  expanded,
  expand,
  locale,
  reload,
  appendTasks,
  appendActivity,
  change,
  execute,
  showHandover,
}: ReturnType<typeof useTaskScreen>): ReactElement {
  if (load.kind === "loading")
    return <LoadingFeedback message={copy.loading} />;
  if (load.kind === "error")
    return (
      <RetryNotice
        message={load.message}
        retryLabel={copy.retry}
        onRetry={reload}
      />
    );

  const data = load.data;
  if (data.kind === "list") {
    const { page } = data;
    const current = page.tasks.filter((t) => t.state !== completed);
    const archived = page.tasks.filter((t) => t.state === completed);
    const openCount = page.openCount ?? current.length;
    const completedCount = page.completedCount ?? archived.length;
    const attention =
      page.attention === AgentTaskAttention.AGENT_TASK_ATTENTION_APPROVAL
        ? copy.approval
        : page.attention === AgentTaskAttention.AGENT_TASK_ATTENTION_CONNECTION
          ? copy.reconnect
          : null;
    const row = (task: AgentTaskSummary): ReactElement => {
      const tag = task.running
        ? copy.running
        : task.state === pausedState
          ? copy.paused
          : task.state === completed
            ? task.completedAtMs === undefined
              ? copy.completed
              : time(task.completedAtMs)
            : task.nextAtMs !== undefined
              ? time(task.nextAtMs)
              : task.dueAtMs !== undefined
                ? time(task.dueAtMs)
                : task.lastCheckedAtMs !== undefined
                  ? copy.checked + " · " + time(task.lastCheckedAtMs)
                  : null;
      return (
        <button
          type="button"
          key={task.taskId}
          className={classes.row}
          data-task-id={task.taskId}
          onClick={() => select(task.taskId)}
        >
          <span className={classes.body}>
            <strong>{task.title}</strong>
            {task.summary && <small>{task.summary}</small>}
          </span>
          {tag && (
            <span className={classes.tag}>
              {task.state === pausedState && <Icon name="pause" size={13} />}
              {tag}
            </span>
          )}
          <NavigationIcon name="forward" size="sm" />
        </button>
      );
    };
    return (
      <section
        className={classes.tasks}
        data-preview={preview}
        aria-label={copy.tasks}
      >
        {preview && (
          <button
            type="button"
            className={classes.link}
            onClick={page.tasks.length ? showAll : openAgentChat}
          >
            <strong>
              {copy.tasks}
              {openCount > 0 && (
                <span>
                  {openCount}
                  {locale.startsWith("ko") ? "개" : ""}
                </span>
              )}
            </strong>
            <span>
              {page.tasks.length ? copy.viewAll : copy.chat}
              <NavigationIcon name="forward" size="sm" />
            </span>
          </button>
        )}
        {!preview && attention && (
          <Button variant="light" onClick={openAgentChat}>
            {attention}
          </Button>
        )}
        {!page.tasks.length && (
          <Text size="sm" mt="sm" c="dimmed">
            {copy.empty}
          </Text>
        )}
        {(preview ? current.slice(0, 2) : current).map(row)}
        {!preview && completedCount > 0 && (
          <>
            <button
              type="button"
              className={classes.fold}
              aria-expanded={past}
              onClick={() => togglePast(!past)}
            >
              <NavigationIcon name={past ? "down" : "forward"} size="sm" />
              {copy.past.replace("{n}", String(completedCount))}
            </button>
            {past && archived.map(row)}
          </>
        )}
        {notice && <Alert role="alert">{notice.message}</Alert>}
        {!preview && page.nextCursor && (
          <Button
            variant="default"
            leftSection={<NavigationIcon name="down" size="sm" />}
            loading={busy}
            onClick={appendTasks}
          >
            {copy.more}
          </Button>
        )}
      </section>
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

  const focus = (reportId: string | undefined): void =>
    openChat({ taskId: summary.taskId, title: summary.title, reportId });

  const revision = summary.revision;
  const handover = expanded && document?.revision === revision;
  return (
    <section className={classes.view}>
      <div className={classes.title}>
        <h2>{summary.title}</h2>
        <Menu position="bottom-end" withinPortal={false}>
          <Menu.Target>
            <ActionIcon
              variant="subtle"
              disabled={busy}
              aria-label={copy.actions}
            >
              <Icon name="more" size={21} />
            </ActionIcon>
          </Menu.Target>
          <Menu.Dropdown>
            {activity.canRunOnce && (
              <Menu.Item onClick={() => execute(summary)}>{copy.run}</Menu.Item>
            )}
            {ready && (
              <Menu.Item onClick={() => change("pause", summary)}>
                {copy.pause}
              </Menu.Item>
            )}
            {paused && (
              <Menu.Item onClick={() => change("resume", summary)}>
                {copy.resume}
              </Menu.Item>
            )}
            {(ready || paused) && (
              <Menu.Item
                onClick={() => setConfirm({ edit: "complete", revision })}
              >
                {copy.complete}
              </Menu.Item>
            )}
            {summary.state === completed && (
              <Menu.Item onClick={() => change("reopen", summary)}>
                {copy.reopen}
              </Menu.Item>
            )}
            <Menu.Item
              color="red"
              onClick={() => setConfirm({ edit: "delete", revision })}
            >
              {copy.delete}
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </div>
      {summary.summary && (
        <p className={classes.description}>{summary.summary}</p>
      )}
      {(paused || summary.state === completed) && (
        <div className={classes.prompt}>
          <strong>{paused ? copy.paused : copy.completed}</strong>
          <Button
            variant="default"
            disabled={busy}
            onClick={() => change(paused ? "resume" : "reopen", summary)}
          >
            {paused ? copy.resume : copy.reopen}
          </Button>
        </div>
      )}
      {summary.dueAtMs !== undefined && (
        <small>
          {copy.due} · {time(summary.dueAtMs)}
        </small>
      )}
      {summary.resumeAtMs !== undefined && (
        <small>
          {copy.resumes} · {time(summary.resumeAtMs)}
        </small>
      )}
      {activity.lastCheckedAtMs !== undefined && (
        <small>
          {copy.checked} · {time(activity.lastCheckedAtMs)}
        </small>
      )}
      {activity.review?.outcome ===
        AgentTaskReviewOutcome.AGENT_TASK_REVIEW_OUTCOME_FAILED && (
        <Alert>{copy.reviewError}</Alert>
      )}
      {activity.executions.filter(canStop).map((run) => (
        <div key={run.runId} className={classes.prompt}>
          <strong>{runStates[run.state]}</strong>
          <Button
            variant="light"
            color="red"
            disabled={busy}
            onClick={() => execute(summary, run.runId)}
          >
            {copy.stop}
          </Button>
        </div>
      ))}
      {notice && notice.handoverRevision === undefined && !confirm && (
        <Alert role="alert">{notice.message}</Alert>
      )}
      {data.working && (
        <div className={classes.block}>
          <ConversationMarkdown text={data.working} />
        </div>
      )}
      {activity.schedules.length > 0 && (
        <div className={classes.block}>
          <h3>{copy.schedule}</h3>
          {activity.schedules.map((s) => (
            <div className={classes.schedule} key={s.scheduleId}>
              <Icon name="cal" />
              <div>
                <strong>
                  {s.title ??
                    (s.fixedReminder ? copy.reminder : copy.scheduled)}
                </strong>
                <small>{recurrence(s, copy)}</small>
                {s.calendarNeedsResolution && <small>{copy.calendar}</small>}
              </div>
              <div className={classes.date}>
                {s.pendingAtMs !== undefined && (
                  <div>
                    {copy.pending} · {time(s.pendingAtMs, s.timeZone)}
                  </div>
                )}
                {s.nextAtMs !== undefined && time(s.nextAtMs, s.timeZone)}
                <small>{s.timeZone}</small>
              </div>
            </div>
          ))}
        </div>
      )}
      <div className={classes.block}>
        <div className={classes.line}>
          <h3>{copy.activity}</h3>
          {activity.conversationId && (
            <Button
              type="button"
              variant="default"
              rightSection={<NavigationIcon name="forward" size="sm" />}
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
        </div>
        {!activity.executions.length && <small>{copy.noRuns}</small>}
        {activity.executions.map((run) => (
          <div key={run.runId} className={classes.activity}>
            <small>
              {time(run.finishedAtMs ?? run.admittedAtMs)}
              {" · " + runStates[run.state]}
            </small>
            {run.reportMessageId && activity.conversationId ? (
              <button
                type="button"
                className={classes.report}
                onClick={() => focus(run.reportMessageId)}
              >
                {run.evidence || copy.report}
                <NavigationIcon name="forward" size="sm" />
              </button>
            ) : (
              run.evidence && <span>{run.evidence}</span>
            )}
          </div>
        ))}
        {activity.nextCursor && (
          <Button
            variant="default"
            leftSection={<NavigationIcon name="down" size="sm" />}
            loading={busy}
            onClick={appendActivity}
          >
            {copy.more}
          </Button>
        )}
      </div>
      {detail.hasHandover && (
        <>
          <button
            type="button"
            className={classes.fold}
            aria-expanded={handover}
            disabled={busy}
            onClick={() => {
              expand(!handover);
              if (document?.revision !== revision) showHandover(summary);
            }}
          >
            <NavigationIcon name={handover ? "down" : "forward"} size="sm" />
            {handover ? copy.hide : copy.handover}
          </button>
          {notice?.handoverRevision === revision && (
            <RetryNotice
              message={notice.message}
              retryLabel={copy.retry}
              disabled={busy}
              onRetry={() => showHandover(summary)}
            />
          )}
          {handover && <ConversationMarkdown text={document.text} />}
        </>
      )}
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
            {notice && <Alert role="alert">{notice.message}</Alert>}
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
    </section>
  );
}

const completed = AgentTaskState.AGENT_TASK_STATE_COMPLETED;
const pausedState = AgentTaskState.AGENT_TASK_STATE_PAUSED;
const paths = {
  pause: "M8 5v14M16 5v14",
  chat: "M21 11.5a9 9 0 0 1-13 8L3 21l1.4-5A9 9 0 1 1 21 11.5z",
  cal: "M4 5h16v16H4z M8 3v4M16 3v4M4 10h16 M8 14h2M14 14h2M8 17h2",
};
function Icon({
  name,
  size = 18,
}: {
  name: keyof typeof paths | "more";
  size?: number;
}): ReactElement {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {name === "more" ? (
        [5, 12, 19].map((cx) => (
          <circle
            key={cx}
            cx={cx}
            cy="12"
            r="1.35"
            stroke="none"
            fill="currentColor"
          />
        ))
      ) : (
        <path d={paths[name]} />
      )}
    </svg>
  );
}
function recurrence(s: AgentTaskSchedule, c: typeof en): string {
  switch (s.recurrence) {
    case Recurrence.AGENT_TASK_RECURRENCE_ONCE:
      return c.once;
    case Recurrence.AGENT_TASK_RECURRENCE_DAILY:
      return c.daily;
    case Recurrence.AGENT_TASK_RECURRENCE_WEEKDAYS:
      return c.weekdays;
    case Recurrence.AGENT_TASK_RECURRENCE_WEEKLY:
      return c.weekly;
    case Recurrence.AGENT_TASK_RECURRENCE_MONTHLY:
      return c.monthly;
    case Recurrence.AGENT_TASK_RECURRENCE_LAST_DAY_OF_MONTH:
      return c.lastDay;
    case Recurrence.AGENT_TASK_RECURRENCE_ELAPSED_SECONDS:
      return c.interval.replace("{n}", String(s.elapsedSeconds));
    default:
      return c.schedule;
  }
}
