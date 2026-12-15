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

test("busy, retired and replayed leases never open media or end someone else's call", async () => {
  for (const lease of [
    { type: "busy" },
    { type: "retired" },
    { type: "current", callId: "prior", expiresAt: Date.now() + 60000 },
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
    expiresAt: Date.now() + 60000,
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
        start: async () => ({ type: "admitted", callId: "old", expiresAt: 1 }),
        end: async (id) => closed.push(id),
      },
      forbidden,
      noMedia,
    ),
    { name: "AbortError" },
  );
  assert.deepEqual(closed, ["old"]);
});
