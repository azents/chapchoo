import assert from "node:assert/strict";
import test from "node:test";
import {
  activityStatus,
  chatCopy,
  chatProgressStatus,
} from "@chapchoo/chat/copy";
import { computerCopy } from "@chapchoo/web-core/computer-messages";
import { computerChatSendAvailable } from "@chapchoo/web-core/computer-observation";
import { chatStatus } from "./chatStatus.ts";
import type { ComputerView } from "@chapchoo/web-core/computer";

const computer: ComputerView = {
  kind: "cloud",
  operation: "start",
  intent: "running",
  requestId: "request",
  power: "running",
  lastKnownPower: "running",
  phase: "completed",
  management: "connected",
  connector: "connected",
  saved: "verified",
  observedAt: 1,
  actions: [],
  forceRemoveAvailable: false,
  startDelayed: false,
  preparationRetryAvailable: false,
};
const copy = chatCopy("ko-KR");
const base: Parameters<typeof chatStatus>[0] = {
  computer,
  activity: "working",
  foreground: "working",
  read: "ready",
  stale: false,
  computerCopy: computerCopy("ko-KR"),
  activityLabel: (activity) => activityStatus(copy, activity),
  progress: { kind: "thinking" },
  progressLabel: (progress) => chatProgressStatus(copy, progress),
};

void test("retained running observations cannot preserve the status chip in an observation gap", () => {
  for (const gap of [
    { computer: { ...computer, power: "unknown" as const } },
    { computer: { ...computer, connector: "disconnected" as const } },
    { read: "error" as const },
    { stale: true },
  ]) {
    assert.deepEqual(chatStatus({ ...base, ...gap }), {
      label: "",
      refreshing: true,
    });
  }
  assert.deepEqual(chatStatus(base), {
    label: "생각 중",
    refreshing: false,
    working: true,
  });
});

void test("localizes only positively observed activity and prioritizes waits", () => {
  for (const [progress, label] of [
    [{ kind: "thinking" }, "생각 중"],
    [{ kind: "computer" }, "컴퓨터 사용 중"],
    [{ kind: "writing" }, "작성 중"],
    [{ kind: "otherBuiltin" }, "작업 중"],
    [{ kind: "external" }, "외부 도구 사용 중"],
    [{ kind: "external", displayName: "Notion" }, "Notion 사용 중"],
  ] satisfies [Parameters<typeof chatProgressStatus>[1], string][]) {
    assert.deepEqual(chatStatus({ ...base, progress }), {
      label,
      refreshing: false,
      working: true,
    });
    assert.deepEqual(chatStatus({ ...base, progress, waitingForInput: true }), {
      label: copy.requiresAction,
      refreshing: false,
    });
    assert.deepEqual(chatStatus({ ...base, progress, withdrawing: true }), {
      label: "",
      refreshing: false,
    });
  }
  assert.deepEqual(chatStatus({ ...base, progress: void 0 }), {
    label: "",
    refreshing: true,
  });
});

void test("known Computer lifecycle and stopped power supersede retained native work", () => {
  for (const [value, label] of [
    [{ ...computer, power: "stopped" as const }, base.computerCopy.stopped],
    [{ ...computer, phase: "accepted" as const }, base.computerCopy.starting],
    [
      {
        ...computer,
        operation: "stop" as const,
        intent: "stopped" as const,
        phase: "accepted" as const,
      },
      base.computerCopy.retiring,
    ],
    [
      {
        ...computer,
        operation: "restart" as const,
        phase: "retiring" as const,
      },
      base.computerCopy.checkingRestart,
    ],
  ] satisfies [ComputerView, string][]) {
    assert.deepEqual(chatStatus({ ...base, computer: value }), {
      label,
      refreshing: false,
    });
  }
});

void test("only missing authentication and explicit current launch failures produce an error indicator", () => {
  assert.deepEqual(
    chatStatus({ ...base, foreground: "unavailable", activity: "unavailable" }),
    { label: "", refreshing: true },
  );
  const inactive = { ...base, foreground: "unavailable" as const };
  for (const activity of [
    "startFailed",
    "sourceUnavailable",
    "retirementUnknown",
  ] as const) {
    assert.deepEqual(chatStatus({ ...inactive, activity }), {
      label: "",
      refreshing: false,
    });
  }
  assert.deepEqual(
    chatStatus({
      ...inactive,
      activity: "authenticationRequired",
    }),
    {
      label: "Codex 인증 필요",
      refreshing: false,
      issue: "authenticationRequired",
    },
  );
  for (const issue of ["executableMissing", "spawnFailed"] as const) {
    const launch = { ...inactive, codexLaunchFailure: issue };
    assert.deepEqual(chatStatus(launch), {
      label: "Codex 실행 실패",
      refreshing: false,
      issue,
    });
    assert.equal(chatStatus({ ...launch, read: "error" }).issue, void 0);
    assert.equal(chatStatus({ ...launch, foreground: "idle" }).issue, void 0);
  }
  assert.deepEqual(
    chatStatus({ ...inactive, computer: { ...computer, phase: "blocked" } }),
    { label: "", refreshing: false },
  );
});

void test("Mac availability uses the current Agent Connector independently of Cloud power", () => {
  const mac: ComputerView = {
    ...computer,
    kind: "local",
    connector: "disconnected",
    intent: "stopped",
    power: "unknown",
  };
  assert.equal(computerChatSendAvailable(mac, false), false);
  assert.deepEqual(chatStatus({ ...base, computer: mac }), {
    label: "Mac이 오프라인이에요",
    refreshing: false,
  });
  const connected: ComputerView = { ...mac, connector: "connected" };
  assert.equal(computerChatSendAvailable(connected, true), false);
  assert.equal(computerChatSendAvailable(connected, false), true);
  assert.deepEqual(chatStatus({ ...base, computer: connected }), {
    label: "생각 중",
    refreshing: false,
    working: true,
  });
  const stoppedCloud: ComputerView = {
    ...mac,
    kind: "cloud",
    power: "stopped",
  };
  assert.equal(computerChatSendAvailable(stoppedCloud, false), false);
  assert.equal(
    computerChatSendAvailable(
      {
        ...stoppedCloud,
        actions: [{ action: "start", available: true, reason: null }],
      },
      false,
    ),
    true,
  );
});
