// A single admitted browser call owns its media. No credentials, history or
// transcript events cross this boundary; the caller supplies scoped signaling.
export interface VoicePeerEnvironment {
  microphone(): Promise<MediaStream>;
  peer(): RTCPeerConnection;
  audio(): HTMLAudioElement;
  stream(track: MediaStreamTrack): MediaStream;
}

const browser: VoicePeerEnvironment = {
  microphone: () =>
    navigator.mediaDevices.getUserMedia({ audio: true, video: false }),
  peer: () => new RTCPeerConnection(),
  audio: () => new Audio(),
  stream: (track) => new MediaStream([track]),
};
const disconnectedGraceMs = 10_000;

export interface VoicePeer {
  mute(): void;
  unmute(): Promise<void>;
  close(): void;
}

export class VoiceMicrophoneError extends Error {
  readonly reason: "missing" | "denied" | "unavailable";

  constructor(cause?: unknown) {
    super("Microphone capture failed", { cause });
    const name = cause instanceof DOMException ? cause.name : undefined;
    switch (name) {
      case "NotFoundError":
        this.reason = "missing";
        break;
      case "NotAllowedError":
      case "SecurityError":
        this.reason = "denied";
        break;
      default:
        this.reason = "unavailable";
    }
  }
}

function stopped(): DOMException {
  return new DOMException("Call ended", "AbortError");
}

function release(stream: MediaStream | null): void {
  stream?.getTracks().forEach((track) => track.stop());
}

function until(
  target: EventTarget,
  event: string,
  ready: () => boolean,
  signal: AbortSignal,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const clear = (): void => {
      target.removeEventListener(event, check);
      signal.removeEventListener("abort", check);
    };
    const check = (): void => {
      if (signal.aborted) {
        clear();
        reject(stopped());
      } else if (ready()) {
        clear();
        resolve();
      }
    };
    target.addEventListener(event, check);
    signal.addEventListener("abort", check);
    check();
  });
}

/** Called only after admission. Abort/end synchronously releases any already
 * owned tracks; a permission result delivered after cancellation releases itself. */
export async function openVoicePeer(
  signal: AbortSignal,
  exchange: (offer: string, signal: AbortSignal) => Promise<string>,
  interrupted: () => void,
  env: VoicePeerEnvironment = browser,
): Promise<VoicePeer> {
  signal.throwIfAborted();
  const lifetime = new AbortController();
  const pc = env.peer();
  let audio: HTMLAudioElement | null = null;
  let mic: MediaStream | null = null;
  let generation = 0;
  let sender: RTCRtpSender | null = null;
  let connected = false;
  let disconnectedTimer: ReturnType<typeof setTimeout> | undefined;
  const close = (): void => {
    if (lifetime.signal.aborted) return;
    lifetime.abort();
    signal.removeEventListener("abort", close);
    clearTimeout(disconnectedTimer);
    generation++;
    release(mic);
    mic = null;
    pc.onconnectionstatechange = null;
    pc.ontrack = null;
    pc.close();
    if (audio) {
      audio.pause();
      audio.srcObject = null;
    }
  };
  const failed = (): void => {
    if (lifetime.signal.aborted) return;
    close();
    if (connected) interrupted();
  };
  signal.addEventListener("abort", close, { once: true });
  const capture = async (
    epoch: number,
  ): Promise<{ stream: MediaStream; track: MediaStreamTrack }> => {
    let stream: MediaStream;
    try {
      stream = await env.microphone();
    } catch (error) {
      if (lifetime.signal.aborted || generation !== epoch) throw stopped();
      throw new VoiceMicrophoneError(error);
    }
    if (lifetime.signal.aborted || generation !== epoch) {
      release(stream);
      throw stopped();
    }
    const track = stream.getAudioTracks()[0];
    if (!track) {
      release(stream);
      throw new VoiceMicrophoneError();
    }
    track.addEventListener(
      "ended",
      () => {
        if (mic === stream) failed();
      },
      { once: true },
    );
    return { stream, track };
  };
  const mute = (): void => {
    generation++;
    const old = mic;
    mic = null;
    release(old);
  };
  const unmute = async (): Promise<void> => {
    if (lifetime.signal.aborted || !sender) throw stopped();
    if (mic) return;
    const epoch = ++generation;
    const { stream, track } = await capture(epoch);
    if (lifetime.signal.aborted || generation !== epoch) {
      release(stream);
      throw stopped();
    }
    mic = stream;
    try {
      await sender.replaceTrack(track);
      if (lifetime.signal.aborted || generation !== epoch) throw stopped();
    } catch (error) {
      if (mic === stream) mute();
      throw error;
    }
  };
  // Permission prompts and native signaling may never settle. Cancellation
  // must return control to the composer without waiting for either producer.
  const negotiate = async (): Promise<VoicePeer> => {
    const epoch = generation;
    const { stream, track } = await capture(epoch);
    if (lifetime.signal.aborted) {
      release(stream);
      throw stopped();
    }
    mic = stream;
    sender = pc.addTrack(track, stream);
    pc.createDataChannel("oai-events");
    const playback = new EventTarget();
    let playing = false;
    pc.ontrack = ({ track, transceiver }): void => {
      if (
        track.kind !== "audio" ||
        transceiver.sender !== sender ||
        lifetime.signal.aborted
      )
        return;
      track.addEventListener("ended", failed, {
        once: true,
        signal: lifetime.signal,
      });
      if (track.readyState !== "live") return failed();
      audio ??= env.audio();
      audio.srcObject = env.stream(track);
      void audio
        .play()
        .then(() => {
          if (!lifetime.signal.aborted && track.readyState === "live") {
            playing = true;
            playback.dispatchEvent(new Event("playing"));
          }
        })
        .catch(failed);
    };
    pc.onconnectionstatechange = (): void => {
      if (pc.connectionState === "disconnected") {
        disconnectedTimer ??= setTimeout(() => {
          disconnectedTimer = undefined;
          if (pc.connectionState === "disconnected") failed();
        }, disconnectedGraceMs);
        return;
      }
      clearTimeout(disconnectedTimer);
      disconnectedTimer = undefined;
      if (pc.connectionState === "failed" || pc.connectionState === "closed") {
        failed();
      }
    };
    await pc.setLocalDescription(await pc.createOffer());
    await until(
      pc,
      "icegatheringstatechange",
      () => pc.iceGatheringState === "complete",
      lifetime.signal,
    );
    const offer = pc.localDescription?.sdp;
    if (!offer) throw new Error("No audio offer");
    const answer = await exchange(offer, lifetime.signal);
    lifetime.signal.throwIfAborted();
    await pc.setRemoteDescription({ type: "answer", sdp: answer });
    if (
      !pc
        .getTransceivers()
        .some((t) => t.sender === sender && t.currentDirection === "sendrecv")
    ) {
      throw new Error("Two-way audio was not negotiated");
    }
    await until(
      pc,
      "connectionstatechange",
      () => pc.connectionState === "connected",
      lifetime.signal,
    );
    await until(playback, "playing", () => playing, lifetime.signal);
    lifetime.signal.throwIfAborted();
    connected = true;
    return { mute, unmute, close };
  };
  const timeout = setTimeout(failed, 30_000);
  let abortListener: (() => void) | undefined;
  try {
    const cancelled = new Promise<never>((_, reject) => {
      abortListener = (): void => reject(stopped());
      lifetime.signal.addEventListener("abort", abortListener, { once: true });
    });
    return await Promise.race([negotiate(), cancelled]);
  } catch (error) {
    close();
    throw error;
  } finally {
    clearTimeout(timeout);
    if (abortListener)
      lifetime.signal.removeEventListener("abort", abortListener);
  }
}
