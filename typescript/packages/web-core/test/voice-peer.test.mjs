import assert from "node:assert/strict";
import test from "node:test";
import { openVoicePeer, VoiceMicrophoneError } from "../dist/voice-peer.js";
import { startVoiceSession } from "../dist/voice-session.js";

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
  const remote = Object.assign(new EventTarget(), {
    kind: "audio",
    readyState: "live",
  });
  const transceiver = { currentDirection: "sendrecv", sender: null };
  const audio = { play: () => Promise.resolve(), pause() {} };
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
      transceiver.sender = {
        replaceTrack: async (track) => {
          this.replaced.push(track);
        },
      };
      return transceiver.sender;
    },
    getTransceivers: () => [transceiver],
    createDataChannel(label) {
      assert.equal(label, "oai-events");
    },
    async setRemoteDescription(description) {
      this.answers.push(description);
      if (transceiver.currentDirection === "sendrecv")
        this.ontrack({ track: remote, transceiver });
      this.connectionState = "connected";
      this.dispatchEvent(new Event("connectionstatechange"));
    },
    close() {
      this.closed = true;
    },
  });
  return {
    peer,
    remote,
    transceiver,
    audio,
    env: {
      microphone: getMic,
      peer: () => peer,
      audio: () => audio,
      stream: (track) => ({ getTracks: () => [track] }),
    },
  };
}

for (const retired of [false, true]) {
  test(`remote media close releases capture before checking retirement (${retired})`, async () => {
    const mic = microphone();
    const { env, remote, peer } = fixture(async () => mic);
    const inspected = Promise.withResolvers();
    const classified = Promise.withResolvers();
    const ended = [];
    const report = Promise.withResolvers();
    await startVoiceSession(
      new AbortController().signal,
      {
        start: async () => ({
          type: "admitted",
          callId: "one",
          remainingMs: 60000,
        }),
        renew: () => assert.fail("unexpected renewal"),
        exchange: async () => "fixture-answer",
        end: async (id) => {
          ended.push(id);
        },
        isRetired: (id) => {
          inspected.resolve(id);
          return classified.promise;
        },
      },
      report.resolve,
      env,
    );
    remote.dispatchEvent(new Event("ended"));
    assert.equal(await inspected.promise, "one");
    assert.equal(mic.track.stopped, true);
    assert.equal(peer.closed, true);
    assert.deepEqual(ended, []);
    classified.resolve(retired);
    assert.equal(await report.promise, retired);
    assert.deepEqual(ended, retired ? [] : ["one"]);
  });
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

test("the original peer survives a brief disconnect and retires on a sustained one", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const mic = microphone();
  const { env, peer } = fixture(async () => mic);
  let interruptions = 0;
  const call = await openVoicePeer(
    new AbortController().signal,
    async () => "fixture-answer",
    () => interruptions++,
    env,
  );
  const transition = (state) => {
    peer.connectionState = state;
    peer.onconnectionstatechange();
  };
  transition("disconnected");
  t.mock.timers.tick(5_000);
  assert.equal(mic.track.stopped, false);
  transition("connected");
  t.mock.timers.tick(5_000);
  assert.equal(peer.closed, false);
  assert.equal(interruptions, 0);

  transition("disconnected");
  t.mock.timers.tick(10_000);
  assert.equal(peer.closed, true);
  assert.equal(mic.track.stopped, true);
  assert.equal(interruptions, 1);
  call.close();
  assert.equal(interruptions, 1);
});

test("data-only or one-way answers cannot report a connected call", async () => {
  for (const direction of [null, "recvonly", "sendonly", "inactive"]) {
    const mic = microphone();
    const ctx = fixture(async () => mic);
    ctx.transceiver.currentDirection = direction;
    await assert.rejects(
      openVoicePeer(
        new AbortController().signal,
        async () => "answer",
        () => assert.fail(),
        ctx.env,
      ),
      /Two-way audio/,
    );
    assert.equal(mic.track.stopped, true);
  }
});

test("waits for playback and retires capture when the remote track ends", async () => {
  const mic = microphone();
  const ctx = fixture(async () => mic);
  const entered = Promise.withResolvers();
  const allow = Promise.withResolvers();
  ctx.audio.play = () => {
    entered.resolve();
    return allow.promise;
  };
  let interruptions = 0;
  const call = openVoicePeer(
    new AbortController().signal,
    async () => "answer",
    () => interruptions++,
    ctx.env,
  );
  await entered.promise;
  assert.equal(
    await Promise.race([call, Promise.resolve("pending")]),
    "pending",
  );
  allow.resolve();
  await call;
  ctx.remote.readyState = "ended";
  ctx.remote.dispatchEvent(new Event("ended"));
  assert.equal(interruptions, 1);
  assert.equal(mic.track.stopped, true);
  assert.equal(ctx.peer.closed, true);
});

test("unmute reports capture failure without sending audio", async () => {
  const mic = microphone();
  const ctx = fixture(async () => {
    if (mic.track.stopped)
      throw new DOMException("Disconnected", "NotFoundError");
    return mic;
  });
  const call = await openVoicePeer(
    new AbortController().signal,
    async () => "answer",
    () => assert.fail(),
    ctx.env,
  );
  call.mute();
  await assert.rejects(
    call.unmute(),
    (error) =>
      error instanceof VoiceMicrophoneError && error.reason === "missing",
  );
  assert.deepEqual(ctx.peer.replaced, []);
  call.close();
});

test("a failed offer exchange closes the peer and does not keep recording", async () => {
  const mic = microphone();
  const ctx = fixture(async () => mic);
  const rejected = new DOMException("Signaling denied", "NotAllowedError");
  await assert.rejects(
    openVoicePeer(
      new AbortController().signal,
      async () => {
        throw rejected;
      },
      () => assert.fail(),
      ctx.env,
    ),
    (error) => error === rejected,
  );
  assert.equal(mic.track.stopped, true);
  assert.equal(ctx.peer.closed, true);
});
