import {
  CallCaptionBatch,
  CallCaptionRead,
  OwnerCallAnswer,
  OwnerCallLeaseRequest,
  OwnerCallLeaseResult,
  OwnerCallOffer,
} from "@chapchoo/rpc-client/wire/conversations";
import { invoke } from "@tauri-apps/api/core";
import { connectionErrorKind } from "./clientConnections";
import { callClient } from "./clientProtocol";
import type { ClientScope } from "./clientProtocol";
import type { VoiceCallTransport } from "@chapchoo/chat/containers/useVoiceCall";

export function desktopVoice(scope?: ClientScope): VoiceCallTransport {
  async function call<Input, Result>(
    operation: string,
    requestType: { encode(value: Input): { finish(): Uint8Array } },
    responseType: { decode(bytes: Uint8Array): Result },
    request: Input,
  ): Promise<Result> {
    if (scope) {
      return callClient(scope, operation, requestType, responseType, request);
    }
    const reply = await invoke<number[]>("desktop_local_voice", {
      operation,
      payload: Array.from(requestType.encode(request).finish()),
    });
    return responseType.decode(Uint8Array.from(reply));
  }

  return {
    async lease(target, action): ReturnType<VoiceCallTransport["lease"]> {
      const result = await call(
        "call_lease",
        OwnerCallLeaseRequest,
        OwnerCallLeaseResult,
        {
          ...target,
          ...(action.type === "start"
            ? { startAttemptId: action.attemptId }
            : action.type === "renew"
              ? { renewCallId: action.callId }
              : { endCallId: action.callId }),
        },
      );
      const lease = result.admitted ?? result.current;
      if (lease) {
        return {
          type: result.admitted ? "admitted" : "current",
          callId: lease.callId,
          remainingMs: Number(lease.remainingMs),
        };
      }
      return { type: result.busy ? "busy" : "retired" };
    },
    exchange: (request, signal): Promise<OwnerCallAnswer> => {
      signal.throwIfAborted();
      return call(
        "exchange_call_offer",
        OwnerCallOffer,
        OwnerCallAnswer,
        request,
      );
    },
    captions: (request, signal): Promise<CallCaptionBatch> => {
      signal.throwIfAborted();
      return call(
        "read_call_captions",
        CallCaptionRead,
        CallCaptionBatch,
        request,
      );
    },
    authenticationFailed: (error) =>
      connectionErrorKind(error) === "sign_in_required",
    retryCaptions: (error) => connectionErrorKind(error) !== "sign_in_required",
  };
}
