import assert from "node:assert/strict";
import test from "node:test";
import {
  cleanupContainerInspection,
  confirmNativeExecExit,
  nativeReadinessStatus,
  publicationStageEvidence,
  runningSuccessor,
} from "./dockerObservation.ts";
import type { NativeComputer, NativeObservation } from "./dockerObservation.ts";

void test("marker completion waits for the daemon to report that the exec exited", async () => {
  const states = [
    { ContainerID: "fixture", Running: true, ExitCode: null },
    { ContainerID: "fixture", Running: false, ExitCode: 0 },
  ];
  await confirmNativeExecExit(
    "fixture",
    () => {
      const state = states.shift();
      assert.ok(state, "reads only until the exit is observed");
      return Promise.resolve(state);
    },
    new AbortController().signal,
  );
  assert.deepEqual(states, []);
});

void test("marker completion rejects a different container or a nonzero exit immediately", async () => {
  for (const { observation, error } of [
    {
      observation: { ContainerID: "foreign", Running: true, ExitCode: null },
      error: /different container/,
    },
    {
      observation: { ContainerID: "fixture", Running: false, ExitCode: 1 },
      error: /exit=1/,
    },
  ]) {
    let reads = 0;
    await assert.rejects(
      confirmNativeExecExit(
        "fixture",
        () => {
          reads++;
          return Promise.resolve(observation);
        },
        new AbortController().signal,
      ),
      error,
    );
    assert.equal(reads, 1);
  }
});

void test("publication diagnostics expose only independent fixture stages and reject private native output", () => {
  assert.equal(
    publicationStageEvidence("mcp-call-exception\nnot-recorded"),
    "publicationFirst=mcp-call-exception;publicationRefresh=not-recorded",
  );
  assert.equal(
    publicationStageEvidence("mcp-result-accepted\nmcp-result-error"),
    "publicationFirst=mcp-result-accepted;publicationRefresh=mcp-result-error",
  );
  assert.equal(
    publicationStageEvidence("mcp-call-started\r\nnot-recorded"),
    "publicationFirst=mcp-call-started;publicationRefresh=not-recorded",
  );
  for (const output of [
    "private-secret\nnot-recorded",
    "mcp-call-started",
    "mcp-result-error\nnot-recorded\nprivate-secret",
    "mcp-call-started\rnot-recorded",
    "mcp-call-started\r\r\nnot-recorded",
  ]) {
    assert.throws(
      () => publicationStageEvidence(output),
      (error: unknown) =>
        error instanceof Error &&
        error.message ===
          "Conversation fixture publication diagnostics are invalid",
    );
  }
});

void test("cleanup inspection preserves a listed-container disappearance without hiding other failures", async () => {
  const observed = { state: "exited" };
  assert.equal(
    await cleanupContainerInspection(() => Promise.resolve(observed)),
    observed,
  );
  assert.equal(
    await cleanupContainerInspection(() =>
      Promise.reject(Object.assign(new Error("missing"), { statusCode: 404 })),
    ),
    null,
  );
  for (const failure of [
    Object.assign(new Error("forbidden"), { statusCode: 403 }),
    Object.assign(new Error("engine"), { statusCode: 500 }),
    new Error("transport"),
  ]) {
    await assert.rejects(
      cleanupContainerInspection(() => Promise.reject(failure)),
      (error: unknown) => error === failure,
    );
  }
});

const previous: NativeComputer = {
  container: "a".repeat(64),
  volume: "saved-original",
  daemon: "daemon:original",
  user: "10001:10001",
  noCopy: true,
};
const next: NativeComputer = { ...previous, container: "b".repeat(64) };
const removing = {
  Status: "removing",
  Running: false,
  Dead: true,
  Paused: false,
  Restarting: false,
  Error: "",
};
void test("fixture admits a dead old execution only while Docker removes it, without declaring a successor ready", () => {
  const status = nativeReadinessStatus(removing);
  assert.equal(status, "removing");
  assert.equal(
    runningSuccessor(previous, { type: "present", native: previous, status }),
    null,
  );
  assert.throws(() =>
    runningSuccessor(previous, { type: "present", native: next, status }),
  );
});
void test("fixture rejects non-removal death, inconsistent power and native failure without disclosing error text", () => {
  for (const state of [
    { ...removing, Status: "dead" },
    { ...removing, Status: "exited" },
    { ...removing, Status: "running", Running: true },
    { ...removing, Running: true },
    { ...removing, Paused: true },
    { ...removing, Restarting: true },
    { ...removing, Error: "private-native-response" },
  ]) {
    assert.throws(
      () => nativeReadinessStatus(state),
      (error: unknown) =>
        error instanceof Error &&
        error.message.includes("readiness state:") &&
        !error.message.includes("private-native-response"),
    );
  }
});
void test("replacement readiness waits through old-running, absence and created before a distinct verified running successor", () => {
  const sequence: NativeObservation[] = [
    { type: "present", native: previous, status: "running" },
    { type: "present", native: previous, status: "exited" },
    { type: "present", native: previous, status: "removing" },
    { type: "absent", daemon: previous.daemon, volume: previous.volume },
    { type: "present", native: next, status: "created" },
    { type: "present", native: next, status: "running" },
  ];
  assert.deepEqual(
    sequence.map((observation) => runningSuccessor(previous, observation)),
    [null, null, null, null, null, next],
  );
});
void test("replacement readiness never hides changed daemon, original storage or a failed successor", () => {
  for (const observation of [
    { type: "absent", daemon: "daemon:other", volume: previous.volume },
    {
      type: "absent",
      daemon: previous.daemon,
      volume: "replacement-empty-volume",
    },
    {
      type: "present",
      native: { ...next, volume: "replacement-empty-volume" },
      status: "running",
    },
    { type: "present", native: next, status: "exited" },
    { type: "present", native: next, status: "removing" },
  ] satisfies NativeObservation[]) {
    assert.throws(() => runningSuccessor(previous, observation));
  }
});
