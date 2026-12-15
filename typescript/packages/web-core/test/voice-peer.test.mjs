import assert from "node:assert/strict";
import test from "node:test";
import { openVoicePeer } from "../dist/voice-peer.js";

function microphone() {
  const track = Object.assign(new EventTarget(), {
    stopped: false,
    stop() {
      this.stopped = true;
    },
  });
  return { track, getTracks: () => [track], getAudioTracks: () => [track] };
}

function fixture(getMic) {
  const peer = Object.assign(new EventTarget(), {
    connectionState: "new",
    iceGatheringState: "complete",
    localDescription: null,
    answers: [],
    replaced: [],
    closed: false,
    createOffer: async () => ({ type: "offer", sdp: "fixture-offer" }),
    async setLocalDescription(description) {
      this.localDescription = description;
    },
    addTrack() {
      return {
        replaceTrack: async (track) => {
          this.replaced.push(track);
        },
      };
    },
    createDataChannel(label) {
      assert.equal(label, "oai-events");
    },
    async setRemoteDescription(description) {
      this.answers.push(description);
      this.connectionState = "connected";
      this.dispatchEvent(new Event("connectionstatechange"));
    },
    close() {
      this.closed = true;
    },
  });
  return {
    peer,
    env: {
      microphone: getMic,
      peer: () => peer,
      audio: () => assert.fail("unexpected playback"),
      stream: () => assert.fail("unexpected stream"),
    },
  };
}

test("end during permission prompt releases late capture without exchanging an offer", async () => {
  const granted = Promise.withResolvers();
  const mic = microphone();
  const ctx = fixture(() => granted.promise);
  const abort = new AbortController();
  const result = openVoicePeer(
    abort.signal,
    () => assert.fail("late offer"),
    () => assert.fail("explicit end"),
    ctx.env,
  );
  abort.abort();
  await assert.rejects(result, { name: "AbortError" });
  granted.resolve(mic);
  await granted.promise;
  assert.equal(mic.track.stopped, true);
  assert.equal(ctx.peer.closed, true);
});

test("ending before signaling returns stops tracks and ignores the stale answer", async () => {
  const answer = Promise.withResolvers();
  const offered = Promise.withResolvers();
  const mic = microphone();
  const ctx = fixture(async () => mic);
  const abort = new AbortController();
  const result = openVoicePeer(
    abort.signal,
    async (offer) => {
      offered.resolve(offer);
      return answer.promise;
    },
    () => assert.fail("explicit end"),
    ctx.env,
  );
  assert.equal(await offered.promise, "fixture-offer");
  abort.abort();
  assert.equal(mic.track.stopped, true);
  await assert.rejects(result, { name: "AbortError" });
  answer.resolve("fixture-answer");
  await answer.promise;
  assert.deepEqual(ctx.peer.answers, []);
});

test("mute releases the microphone; explicit unmute replaces it and peer failure releases it", async () => {
  const first = microphone(),
    second = microphone();
  const mics = [first, second];
  const ctx = fixture(async () => mics.shift());
  let interruptions = 0;
  const call = await openVoicePeer(
    new AbortController().signal,
    async () => "fixture-answer",
    () => interruptions++,
    ctx.env,
  );
  assert.equal(first.track.stopped, false);
  call.mute();
  assert.equal(first.track.stopped, true);
  await call.unmute();
  assert.deepEqual(ctx.peer.replaced, [second.track]);
  ctx.peer.connectionState = "failed";
  ctx.peer.onconnectionstatechange();
  assert.equal(second.track.stopped, true);
  assert.equal(interruptions, 1);
  call.close();
  assert.equal(interruptions, 1);
});

test("a failed offer exchange closes the peer and does not keep recording", async () => {
  const mic = microphone();
  const ctx = fixture(async () => mic);
  await assert.rejects(
    openVoicePeer(
      new AbortController().signal,
      async () => {
        throw new Error("fixture offline");
      },
      () => assert.fail(),
      ctx.env,
    ),
    /fixture offline/,
  );
  assert.equal(mic.track.stopped, true);
  assert.equal(ctx.peer.closed, true);
});
