import assert from "node:assert/strict";
import test from "node:test";
import { startVoiceSession } from "../dist/voice-session.js";

function forbidden() {
  assert.fail("call was not admitted");
}
const noMedia = {
  microphone: forbidden,
  peer: forbidden,
  audio: forbidden,
  stream: forbidden,
};
const unexpected = { renew: forbidden, end: forbidden, exchange: forbidden };

for (const skew of [-90_000, 90_000]) {
  test(`a stalled renewal expires on elapsed time with clock skew ${skew}`, async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout"] });
    let elapsed = 0;
    t.mock.method(performance, "now", () => elapsed);
    const wall = Date.now();
    t.mock.method(Date, "now", () => wall + skew + elapsed);
    const capture = Promise.withResolvers();
    const prompted = Promise.withResolvers();
    const renewed = Promise.withResolvers();
    const pending = Promise.withResolvers();
    const ended = [];
    const result = startVoiceSession(
      new AbortController().signal,
      {
        ...unexpected,
        start: async () => ({
          type: "admitted",
          callId: "original",
          remainingMs: 60000,
        }),
        renew: (id) => {
          renewed.resolve(id);
          return pending.promise;
        },
        end: async (id) => ended.push(id),
      },
      forbidden,
      {
        ...noMedia,
        peer: () => ({ close() {} }),
        microphone: () => {
          prompted.resolve();
          return capture.promise;
        },
      },
    );
    await prompted.promise;
    elapsed = 30000;
    t.mock.timers.tick(30000);
    assert.equal(await renewed.promise, "original");
    elapsed = 60000;
    t.mock.timers.tick(30000);
    await assert.rejects(result, { name: "AbortError" });
    assert.deepEqual(ended, ["original"]);
    pending.resolve({
      type: "current",
      callId: "original",
      remainingMs: 60000,
    });
    const released = Promise.withResolvers();
    capture.resolve({ getTracks: () => [{ stop: () => released.resolve() }] });
    await released.promise;
  });
}

test("time spent waiting for a late start response consumes the grant", async (t) => {
  let elapsed = 0;
  t.mock.method(performance, "now", () => elapsed);
  const ended = [];
  await assert.rejects(
    startVoiceSession(
      new AbortController().signal,
      {
        ...unexpected,
        start: async () => {
          elapsed = 65000;
          return { type: "admitted", callId: "late", remainingMs: 60000 };
        },
        end: async (id) => ended.push(id),
      },
      forbidden,
      noMedia,
    ),
    { name: "AbortError" },
  );
  assert.deepEqual(ended, ["late"]);
});

test("busy, retired and replayed leases never open media or end someone else's call", async () => {
  for (const lease of [
    { type: "busy" },
    { type: "retired" },
    { type: "current", callId: "prior", remainingMs: 60000 },
  ]) {
    const controller = new AbortController();
    const result = await startVoiceSession(
      controller.signal,
      { ...unexpected, start: async () => lease },
      forbidden,
      noMedia,
    );
    assert.equal(result.type, lease.type === "busy" ? "busy" : "not-admitted");
    controller.abort();
  }
});

test("dismissal during admission releases a late new call without opening the microphone", async () => {
  const controller = new AbortController();
  const pending = Promise.withResolvers();
  const released = Promise.withResolvers();
  const result = startVoiceSession(
    controller.signal,
    {
      ...unexpected,
      start: () => pending.promise,
      end: async (id) => released.resolve(id),
    },
    forbidden,
    noMedia,
  );
  controller.abort();
  await assert.rejects(result, { name: "AbortError" });
  pending.resolve({
    type: "admitted",
    callId: "late",
    remainingMs: 60000,
  });
  assert.equal(await released.promise, "late");
});

test("an already expired admission cannot start media", async () => {
  const closed = [];
  await assert.rejects(
    startVoiceSession(
      new AbortController().signal,
      {
        ...unexpected,
        start: async () => ({
          type: "admitted",
          callId: "old",
          remainingMs: 0,
        }),
        end: async (id) => closed.push(id),
      },
      forbidden,
      noMedia,
    ),
    { name: "AbortError" },
  );
  assert.deepEqual(closed, ["old"]);
});
