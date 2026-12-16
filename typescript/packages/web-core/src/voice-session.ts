import { openVoicePeer } from "./voice-peer.js";
import type { VoicePeer, VoicePeerEnvironment } from "./voice-peer.js";

export type CallLeaseResult =
  | { type: "admitted" | "current"; callId: string; remainingMs: number }
  | { type: "busy" | "retired" };

export interface VoiceSessionTransport {
  start(): Promise<CallLeaseResult>;
  renew(callId: string): Promise<CallLeaseResult>;
  end(callId: string): Promise<void>;
  exchange(callId: string, offer: string, signal: AbortSignal): Promise<string>;
  isRetired?(callId: string): Promise<boolean>;
}

export type WebCallResult =
  { type: "connected"; media: VoicePeer } | { type: "busy" | "not-admitted" };

/** One explicit user action. Never retry physical start on a replayed lease.
 * A late fresh admission is released even if its requesting component is gone. */
export async function startVoiceSession(
  signal: AbortSignal,
  transport: VoiceSessionTransport,
  interrupted: (retired?: boolean) => void,
  env?: VoicePeerEnvironment,
): Promise<WebCallResult> {
  signal.throwIfAborted();
  const life = new AbortController();
  let id: string | undefined;
  let renewal: ReturnType<typeof setTimeout> | undefined;
  let expiry: ReturnType<typeof setTimeout> | undefined;
  let deadline = 0;
  let connected = false;
  const retire = (callId: string): void => {
    void transport.end(callId).catch(() => {});
  };
  const stop = (retireLease: boolean): void => {
    if (life.signal.aborted) return;
    life.abort();
    signal.removeEventListener("abort", close);
    clearTimeout(renewal);
    clearTimeout(expiry);
    if (retireLease && id !== undefined) retire(id);
  };
  const close = (): void => stop(true);
  const fail = (): void => {
    if (life.signal.aborted) return;
    close();
    if (connected) interrupted();
  };
  signal.addEventListener("abort", close, { once: true });
  const schedule = (
    callId: string,
    remainingMs: number,
    sent: number,
  ): void => {
    // The database calculates validity on its own clock. Charge the entire
    // request round-trip against the grant, including response delivery time.
    deadline = sent + remainingMs;
    const remaining = deadline - performance.now();
    if (!Number.isSafeInteger(remainingMs) || remaining <= 0) {
      fail();
      return;
    }
    clearTimeout(expiry);
    expiry = setTimeout(fail, remaining);
    renewal = setTimeout(
      () => {
        const requested = performance.now();
        if (life.signal.aborted || requested >= deadline) {
          fail();
          return;
        }
        void transport
          .renew(callId)
          .then((result) => {
            if (life.signal.aborted) return;
            if (
              result.type !== "current" ||
              result.callId !== callId ||
              performance.now() >= deadline
            ) {
              fail();
              return;
            }
            schedule(callId, result.remainingMs, requested);
          })
          .catch(fail);
      },
      Math.max(1, Math.floor(remaining / 2)),
    );
  };
  let cancel: (() => void) | undefined;
  const run = async (): Promise<WebCallResult> => {
    const requested = performance.now();
    const lease = await transport.start();
    if (life.signal.aborted) {
      if (lease.type === "admitted") retire(lease.callId);
      life.signal.throwIfAborted();
    }
    if (lease.type !== "admitted") {
      signal.removeEventListener("abort", close);
      return { type: lease.type === "busy" ? "busy" : "not-admitted" };
    }
    id = lease.callId;
    schedule(lease.callId, lease.remainingMs, requested);
    life.signal.throwIfAborted();
    const media = await openVoicePeer(
      life.signal,
      (offer, s) => transport.exchange(lease.callId, offer, s),
      () => {
        if (life.signal.aborted) return;
        if (!transport.isRetired) return fail();
        // Release media immediately. Observe the server before sending our own
        // End, so local cleanup cannot make a connection failure look normal.
        stop(false);
        void transport
          .isRetired(lease.callId)
          .catch(() => false)
          .then((retired) => {
            if (!retired) retire(lease.callId);
            if (connected) interrupted(retired);
          });
      },
      env,
    );
    life.signal.throwIfAborted();
    connected = true;
    return {
      type: "connected",
      media: { mute: () => media.mute(), unmute: () => media.unmute(), close },
    };
  };
  try {
    const cancelled = new Promise<never>((_, reject) => {
      cancel = (): void => reject(new DOMException("Call ended", "AbortError"));
      life.signal.addEventListener("abort", cancel, { once: true });
    });
    return await Promise.race([run(), cancelled]);
  } catch (error) {
    close();
    throw error;
  } finally {
    if (cancel) life.signal.removeEventListener("abort", cancel);
  }
}
