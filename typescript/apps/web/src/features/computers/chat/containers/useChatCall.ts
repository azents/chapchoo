import { startVoiceSession } from "@chapchoo/web-core/voice-session";
import { useLayoutEffect, useRef, useState } from "react";
import { trpc } from "@/shared/rpc/client";
import { requestCode } from "@/shared/rpc/request-error";
import type { ChatProps } from "../types";
import type { VoicePeer } from "@chapchoo/web-core/voice-peer";

type Controls = NonNullable<ChatProps["voice"]>;
type Display = Pick<Controls, "phase" | "error">;
const idle: Display = { phase: "idle" };
class UnsupportedCallAdapter extends Error {}
function failure(error: unknown): Display["error"] {
  if (error instanceof UnsupportedCallAdapter) {
    return "unsupported";
  }
  if (error instanceof DOMException && error.name === "NotAllowedError") {
    return "microphone";
  }
  return requestCode(error) === "UNAUTHORIZED"
    ? "authentication"
    : "connection";
}

export function useChatCall(
  agentId: string,
  conversationId?: string,
  nativeSession?: string,
): ChatProps["voice"] {
  // Direct tRPC mutations: no query cache, mutation history or automatic retry
  // for ephemeral offers. Let start settle even after hang-up to retire a late grant.
  const { client } = trpc.useUtils();
  const tab = useRef<string | null>(null);
  const attempt = useRef<AbortController | null>(null);
  const media = useRef<VoicePeer | null>(null);
  const [display, setDisplay] = useState<Display>(idle);
  const [captions, setCaptions] = useState<Controls["captions"]>([]);
  useLayoutEffect(() => {
    function close(): void {
      attempt.current?.abort();
      attempt.current = null;
      media.current = null;
    }
    function hide(): void {
      close();
      setDisplay(idle);
      setCaptions([]);
    }
    setDisplay(idle);
    setCaptions([]);
    window.addEventListener("pagehide", hide);
    return () => {
      window.removeEventListener("pagehide", hide);
      close();
    };
  }, [agentId, conversationId, nativeSession]);

  if (!conversationId || !nativeSession) {
    return;
  }
  const end = (error?: Display["error"]): void => {
    attempt.current?.abort();
    attempt.current = null;
    media.current = null;
    setDisplay({ ...idle, error });
    setCaptions([]);
  };
  return {
    ...display,
    captions,
    start() {
      if (attempt.current) {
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
      const rpc = client.conversations;
      let captionCall: string | null = null;
      void startVoiceSession(
        life.signal,
        {
          start: () =>
            rpc.callLease.mutate({
              ...scope,
              action: { type: "start", attemptId: crypto.randomUUID() },
            }),
          renew: (callId) =>
            rpc.callLease.mutate({
              ...scope,
              action: { type: "renew", callId },
            }),
          end: async (callId) => {
            await rpc.callLease.mutate({
              ...scope,
              action: { type: "end", callId },
            });
          },
          exchange: async (callId, sdp, signal) => {
            const answer = await rpc.exchangeCallOffer.mutate(
              { ...scope, callId, sdp },
              { signal },
            );
            if (answer.adapterUnsupported) {
              throw new UnsupportedCallAdapter();
            }
            captionCall = callId;
            return answer.sdp;
          },
        },
        () => {
          if (attempt.current === life) {
            end("connection");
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
          setDisplay({ phase: "listening" });
          if (captionCall) {
            readCaptions(captionCall);
          }
        })
        .catch((error: unknown) => {
          if (attempt.current === life) {
            end(failure(error));
          }
        });
      function readCaptions(callId: string): void {
        if (life.signal.aborted) {
          return;
        }
        void rpc.readCallCaptions
          .mutate({ ...scope, callId }, { signal: life.signal })
          .then((result) => {
            if (life.signal.aborted) {
              return;
            }
            if (result.ended) {
              setCaptions([]);
              return;
            }
            if (result.deltas.length) {
              setCaptions((prior) => {
                if (life.signal.aborted) {
                  return prior;
                }
                const next = new Map(prior.map((item) => [item.segment, item]));
                for (const delta of result.deltas) {
                  const text =
                    (next.get(delta.segment)?.text ?? "") + delta.text;
                  next.set(delta.segment, {
                    ...delta,
                    text: text.slice(-8192),
                  });
                }
                return Array.from(next.values()).slice(-12);
              });
            }
            window.setTimeout(() => readCaptions(callId), 1000);
          })
          .catch(() => {
            if (!life.signal.aborted) {
              setCaptions([]);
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
              end(failure(error));
            }
          });
      }
    },
    end: () => end(),
  };
}
