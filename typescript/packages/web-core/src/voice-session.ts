import { openVoicePeer } from "./voice-peer.js";
import type { VoicePeer, VoicePeerEnvironment } from "./voice-peer.js";

export type CallLeaseResult =
  | { type: "admitted" | "current"; callId: string; expiresAt: number }
  | { type: "busy" | "retired" };

export interface VoiceSessionTransport {
  start(): Promise<CallLeaseResult>;
  renew(callId: string): Promise<CallLeaseResult>;
  end(callId: string): Promise<void>;
  exchange(callId: string, offer: string, signal: AbortSignal): Promise<string>;
}

export type WebCallResult =
  { type: "connected"; media: VoicePeer } | { type: "busy" | "not-admitted" };

/** One explicit user action. Never retry physical start on a replayed lease.
 * A late fresh admission is released even if its requesting component is gone. */
export async function startVoiceSession(
  signal: AbortSignal,
  transport: VoiceSessionTransport,
  interrupted: () => void,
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
  const close = (): void => {
    if (life.signal.aborted) return;
    life.abort();
    signal.removeEventListener("abort", close);
    clearTimeout(renewal);
    clearTimeout(expiry);
    if (id !== undefined) retire(id);
  };
  const fail = (): void => {
    if (life.signal.aborted) return;
    close();
    if (connected) interrupted();
  };
  signal.addEventListener("abort", close, { once: true });
  const schedule = (callId: string, expiresAt: number): void => {
    const remaining = expiresAt - Date.now();
    if (!Number.isSafeInteger(expiresAt) || remaining <= 0) {
      fail();
      return;
    }
    deadline = expiresAt;
    clearTimeout(expiry);
    expiry = setTimeout(fail, remaining);
    renewal = setTimeout(
      () => {
        if (life.signal.aborted || Date.now() >= deadline) {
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
              Date.now() >= deadline
            ) {
              fail();
              return;
            }
            schedule(callId, result.expiresAt);
          })
          .catch(fail);
      },
      Math.max(1, Math.floor(remaining / 2)),
    );
  };
  let cancel: (() => void) | undefined;
  const run = async (): Promise<WebCallResult> => {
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
    schedule(lease.callId, lease.expiresAt);
    life.signal.throwIfAborted();
    const media = await openVoicePeer(
      life.signal,
      (offer, s) => transport.exchange(lease.callId, offer, s),
      fail,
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
