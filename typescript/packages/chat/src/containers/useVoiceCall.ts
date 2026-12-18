import { VoiceMicrophoneError } from "@chapchoo/web-core/voice-peer";
import { startVoiceSession } from "@chapchoo/web-core/voice-session";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ChatProps } from "../types";
import type { CallLeaseResult } from "@chapchoo/web-core/voice-session";
import type { VoicePeer } from "@chapchoo/web-core/voice-peer";

type Controls = NonNullable<ChatProps["voice"]>;
type Display = Pick<Controls, "phase" | "error">;
const idle: Display = { phase: "idle" };
class UnsupportedCallAdapter extends Error {}
function failure(
  error: unknown,
  transport: VoiceCallTransport,
): Display["error"] {
  if (error instanceof UnsupportedCallAdapter) {
    return "unsupported";
  }
  if (error instanceof VoiceMicrophoneError) {
    switch (error.reason) {
      case "missing":
        return "microphoneMissing";
      case "denied":
        return "microphone";
      case "unavailable":
        return "microphoneUnavailable";
    }
  }
  return transport.authenticationFailed(error)
    ? "authentication"
    : "connection";
}

interface CallScope {
  agentId: string;
  conversationId: string;
  tabId: string;
}

export interface VoiceCallTransport {
  lease(
    scope: CallScope,
    action:
      | { type: "start"; attemptId: string }
      | { type: "renew"; callId: string }
      | { type: "end"; callId: string },
  ): Promise<CallLeaseResult>;
  exchange(
    scope: CallScope & { callId: string; sdp: string },
    signal: AbortSignal,
  ): Promise<{ adapterUnsupported: boolean; sdp: string }>;
  captions(
    scope: CallScope & { callId: string },
    signal: AbortSignal,
  ): Promise<{ callRetired: boolean }>;
  authenticationFailed(error: unknown): boolean;
  retryCaptions(error: unknown): boolean;
}

/** A draft takes over the call slot and clears any previous error. Keep
 * active calls visible even if a retained draft arrives during the call. */
export function useComposerVoice(
  voice: ChatProps["voice"],
  input: string,
  files: readonly File[],
  enqueuePending: boolean,
): ChatProps["voice"] {
  const blocked =
    voice?.phase === "idle" &&
    (Boolean(input.trim()) || files.length > 0 || enqueuePending);
  useLayoutEffect(() => {
    if (blocked && voice?.error) voice.dismissError();
  }, [blocked, voice]);
  return blocked ||
    (voice?.phase === "idle" && voice.canStart === false && !voice.error)
    ? undefined
    : voice;
}

export function useVoiceCall(
  transport: VoiceCallTransport,
  agentId: string,
  refreshMessages: () => void,
  canStart: boolean,
  conversationId?: string,
  nativeSession?: string,
  clientScope?: string,
): ChatProps["voice"] {
  const tab = useRef<string | null>(null);
  const attempt = useRef<AbortController | null>(null);
  const media = useRef<VoicePeer | null>(null);
  const retirement = useRef<{
    key: string;
    promise: Promise<boolean>;
    retry: () => Promise<boolean>;
  } | null>(null);
  const conversationKey = JSON.stringify([
    agentId,
    conversationId,
    clientScope,
  ]);
  const [display, setDisplay] = useState<Display>(idle);
  const [elapsedSeconds, setElapsedSeconds] = useState(0);
  const startedAt = useRef(0);
  const connected = display.phase !== "idle" && display.phase !== "connecting";
  useEffect(() => {
    if (!connected) return;
    const timer = window.setInterval(() => {
      setElapsedSeconds(
        Math.floor((performance.now() - startedAt.current) / 1000),
      );
    }, 1000);
    return () => window.clearInterval(timer);
  }, [connected]);
  useLayoutEffect(() => {
    function close(): void {
      attempt.current?.abort();
      attempt.current = null;
      media.current = null;
    }
    function hide(): void {
      close();
      setDisplay(idle);
    }
    setDisplay(idle);
    window.addEventListener("pagehide", hide);
    return () => {
      window.removeEventListener("pagehide", hide);
      close();
    };
  }, [agentId, conversationId, nativeSession, clientScope]);

  if (!conversationId || !nativeSession) {
    return;
  }
  const end = (error?: Display["error"]): void => {
    attempt.current?.abort();
    attempt.current = null;
    media.current = null;
    setDisplay({ ...idle, error });
  };
  return {
    ...display,
    canStart,
    async waitForEnd() {
      const pending = retirement.current;
      if (!pending || pending.key !== conversationKey) return true;
      const ended = (await pending.promise) || (await pending.retry());
      if (ended && retirement.current === pending) retirement.current = null;
      return ended;
    },
    dismissError: () =>
      setDisplay((current) => (current.error ? idle : current)),
    elapsed: connected
      ? `${String(Math.floor(elapsedSeconds / 60)).padStart(2, "0")}:${String(elapsedSeconds % 60).padStart(2, "0")}`
      : undefined,
    start() {
      if (!canStart || attempt.current) {
        return;
      }
      const life = new AbortController();
      attempt.current = life;
      setDisplay({ phase: "connecting" });
      const scope = {
        agentId,
        conversationId,
        tabId: (tab.current ??= crypto.randomUUID()),
      };
      let captionCall: string | null = null;
      void startVoiceSession(
        life.signal,
        {
          start: () =>
            transport.lease(scope, {
              type: "start",
              attemptId: crypto.randomUUID(),
            }),
          renew: async (callId) => {
            const outcome = await transport.lease(scope, {
              type: "renew",
              callId,
            });
            if (outcome.type === "retired" && attempt.current === life) {
              end();
            }
            return outcome;
          },
          end: async (callId) => {
            const release = () =>
              transport.lease(scope, { type: "end", callId }).then(
                (result) => result.type === "retired",
                () => false,
              );
            const promise = release();
            retirement.current = {
              key: conversationKey,
              promise,
              retry: release,
            };
            await promise;
          },
          isRetired: async (callId) =>
            (
              await transport.captions(
                { ...scope, callId },
                AbortSignal.any([life.signal, AbortSignal.timeout(2000)]),
              )
            ).callRetired,
          exchange: async (callId, sdp, signal) => {
            const answer = await transport.exchange(
              { ...scope, callId, sdp },
              signal,
            );
            if (answer.adapterUnsupported) {
              throw new UnsupportedCallAdapter();
            }
            captionCall = callId;
            return answer.sdp;
          },
        },
        (retired) => {
          if (attempt.current === life) {
            end(retired ? void 0 : "interrupted");
          }
        },
      )
        .then((result) => {
          if (attempt.current !== life) {
            return;
          }
          if (result.type !== "connected") {
            return end(result.type === "busy" ? "busy" : "connection");
          }
          media.current = result.media;
          startedAt.current = performance.now();
          setElapsedSeconds(0);
          setDisplay({ phase: "listening" });
          if (captionCall) {
            readCaptions(captionCall);
          }
        })
        .catch((error: unknown) => {
          if (attempt.current === life) {
            end(failure(error, transport));
          }
        });
      function readCaptions(callId: string): void {
        if (life.signal.aborted) {
          return;
        }
        void transport
          .captions({ ...scope, callId }, life.signal)
          .then((result) => {
            if (life.signal.aborted) {
              return;
            }
            refreshMessages();
            if (result.callRetired) {
              end();
              return;
            }
            window.setTimeout(() => readCaptions(callId), 1000);
          })
          .catch((error: unknown) => {
            if (!life.signal.aborted) {
              if (transport.retryCaptions(error)) {
                window.setTimeout(() => readCaptions(callId), 1000);
              }
            }
          });
      }
    },
    toggleMute() {
      const peer = media.current;
      if (!peer) {
        return;
      }
      if (display.phase === "listening") {
        peer.mute();
        setDisplay({ phase: "muted" });
      } else if (display.phase === "muted") {
        setDisplay({ phase: "resuming" });
        void peer
          .unmute()
          .then(() => {
            if (media.current === peer) {
              setDisplay({ phase: "listening" });
            }
          })
          .catch((error: unknown) => {
            if (media.current === peer) {
              end(failure(error, transport));
            }
          });
      }
    },
    end: () => end(),
  };
}
