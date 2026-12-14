import assert from "node:assert/strict";
import { test } from "node:test";
import { Connectivity, Phase, Power } from "../dist/generated/computers.js";
import { ObservationDeadline, observeStop } from "./observe-stop.mjs";

const blocked = new Error("fixture detail must not be logged");
const deadline = new ObservationDeadline("deadline detail must not be logged");

function harness(computer, overrides = {}) {
  const reports = [];
  const promise = observeStop({
    request: async () => {},
    read: async () => ({ computer }),
    poll: async (read, ready) => {
      if (!ready(await read())) {
        throw deadline;
      }
    },
    ready: ({ computer }, power) => {
      if (computer.phase === Phase.PHASE_BLOCKED) {
        throw blocked;
      }
      return (
        computer.phase === Phase.PHASE_COMPLETED && computer.power === power
      );
    },
    report: (line) => reports.push(line),
    ...overrides,
  });
  return { promise, reports };
}

test("the Stop request failure is classified and never polled", async () => {
  const { promise, reports } = harness(undefined, {
    request: async () => {
      throw blocked;
    },
    poll: () => assert.fail("polled after failed request"),
  });
  await assert.rejects(promise, (error) => error === blocked);
  assert.match(reports[0], /stage=request reason=error phase=unknown/);
});

test("blocked observation keeps the original error and emits only public enums", async () => {
  const { promise, reports } = harness({
    phase: Phase.PHASE_BLOCKED,
    power: Power.POWER_RUNNING,
    management: Connectivity.CONNECTIVITY_CONNECTED,
    connector: "fixture detail must not be logged",
    requestId: "fixture detail must not be logged",
  });
  await assert.rejects(promise, (error) => error === blocked);
  assert.deepEqual(reports, [
    "Provider acceptance: Stop failed stage=poll reason=blocked " +
      "phase=PHASE_BLOCKED power=POWER_RUNNING " +
      "management=CONNECTIVITY_CONNECTED connector=unknown stopObserved=false",
  ]);
});

test("observation deadline surfaces last state without marking it blocked", async () => {
  const { promise, reports } = harness({
    phase: Phase.PHASE_RETIRING,
    power: Power.POWER_RUNNING,
    requestId: "stop",
  });
  await assert.rejects(promise, (error) => error === deadline);
  assert.match(reports[0], /stage=poll reason=deadline phase=PHASE_RETIRING/);
  assert.match(reports[0], /stopObserved=true$/);
});

test("a failed read is distinct from the observation deadline", async () => {
  const { promise, reports } = harness(undefined, {
    read: async () => {
      throw blocked;
    },
  });
  await assert.rejects(promise, (error) => error === blocked);
  assert.match(reports[0], /stage=read reason=error phase=unknown/);
});

test("an observed completed Stop emits no failure line", async () => {
  const { promise, reports } = harness({
    phase: Phase.PHASE_COMPLETED,
    power: Power.POWER_STOPPED,
  });
  await promise;
  assert.deepEqual(reports, []);
});
