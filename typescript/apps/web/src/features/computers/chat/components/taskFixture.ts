import * as wire from "@chapchoo/rpc-client/wire/computers";
import type { AgentTaskClient } from "@chapchoo/chat/agentTaskClient";

const state = wire.AgentTaskState;
const tripAt = BigInt(Date.parse("2026-12-31T20:00:00+09:00"));
const rows = [
  ["morning", "아침 브리핑", "평일마다 일정과 날씨 요약"],
  ["trip", "도쿄 출장 준비", "금요일 출발 · 준비물 2개 남음"],
  ["review", "PR #284 리뷰 대응", "새 리뷰 없음"],
  ["list", "장보기", "우유, 달걀 외 2개"],
  ["weekly", "주간 보고", "매주 금요일 오후 5:00"],
  ["book", "숙소 예약 확인", "예약 확정"],
  ["receipt", "교통비 정산", "영수증 3건 정리"],
] as const;
const tasks = rows.map(([taskId, title, summary], index) =>
  wire.AgentTaskSummary.fromPartial({
    taskId,
    title,
    summary,
    nextAtMs: taskId === "trip" ? tripAt : void 0,
    revision: 1n,
    state:
      index > 4
        ? state.AGENT_TASK_STATE_COMPLETED
        : taskId === "weekly"
          ? state.AGENT_TASK_STATE_PAUSED
          : state.AGENT_TASK_STATE_ACTIVE,
  }),
);
export const taskFixture: AgentTaskClient = {
  list({ limit }) {
    return Promise.resolve(
      wire.AgentTaskPage.fromPartial({
        tasks: tasks.slice(0, limit),
        openCount: 5,
        completedCount: 2,
      }),
    );
  },
  get({ taskId }) {
    const summary = tasks.find((t) => t.taskId === taskId);
    return Promise.resolve(
      wire.AgentTaskDetail.fromPartial({
        summary,
        instruction:
          taskId === "trip"
            ? "금요일 출발에 맞춰 목요일 저녁에 남은 준비물을 알려드려요."
            : rows.find(([id]) => id === taskId)?.[2],
        hasWorkingDocument: taskId === "trip",
        hasHandover: taskId === "trip",
      }),
    );
  },
  document({ field }) {
    const bytes = new TextEncoder().encode(
      field === wire.AgentTaskDocumentField.AGENT_TASK_DOCUMENT_FIELD_HANDOVER
        ? "여권과 항공권은 준비됐어요. 보험은 플랜 선택을 기다리고 있고, 어댑터는 아직 목록에 남아 있어요. 출발 전날 두 항목을 다시 확인해요."
        : "## 준비물\n- [x] 여권\n- [x] 항공권\n- [ ] 여행자 보험\n- [ ] 충전 어댑터",
    );
    return Promise.resolve({ totalBytes: bytes.length, bytes });
  },
  activity({ task }) {
    if (task?.taskId !== "trip") {
      return Promise.resolve(wire.AgentTaskActivity.fromPartial({}));
    }
    return Promise.resolve(
      wire.AgentTaskActivity.fromPartial({
        conversationId: "fixture",
        canRunOnce: true,
        schedules: [
          {
            scheduleId: "once",
            title: "남은 준비물 알림",
            fixedReminder: true,
            nextAtMs: tripAt,
            timeZone: "Asia/Seoul",
            recurrence: wire.AgentTaskRecurrence.AGENT_TASK_RECURRENCE_ONCE,
          },
        ],
        executions: [
          "여행자 보험을 두 가지로 추렸어요.",
          "목록에 충전 어댑터를 추가했어요.",
        ].map((evidence, i) => ({
          evidence,
          runId: String(i),
          state:
            wire.AgentTaskExecutionState.AGENT_TASK_EXECUTION_STATE_SUCCEEDED,
          dueAtMs: tripAt - BigInt(i + 2) * 86400000n,
          reportMessageId: i === 0 ? "report" : void 0,
        })),
      }),
    );
  },
  execute() {
    return Promise.reject(new Error("Read-only fixture"));
  },
  change() {
    return Promise.reject(new Error("Read-only fixture"));
  },
};
export const emptyTaskFixture: AgentTaskClient = {
  ...taskFixture,
  list() {
    return Promise.resolve(wire.AgentTaskPage.fromPartial({}));
  },
};
