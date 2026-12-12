import type { Change, Watch } from "@chapchoo/chat/changes";
import { Channel, invoke } from "@tauri-apps/api/core";
import { connectionErrorKind } from "./clientConnections";
import type { AccountKey } from "./clientConnections";

export interface ClientScope {
  account: AccountKey;
  clientApiUrl: string;
  workspaceId: string;
  agentId?: string;
  agentHandle?: string;
  requireSignIn?: () => void;
}

interface Encoder<Input> {
  encode: (value: Input) => { finish: () => Uint8Array };
}

interface Decoder<Result> {
  decode: (bytes: Uint8Array) => Result;
}

export async function invokeClient<Result>(
  scope: ClientScope,
  command: string,
  args: Record<string, unknown>,
): Promise<Result> {
  const { requireSignIn, ...nativeScope } = scope;
  try {
    return await invoke<Result>(command, { ...args, scope: nativeScope });
  } catch (failure) {
    if (connectionErrorKind(failure) === "sign_in_required") requireSignIn?.();
    throw failure;
  }
}

export async function callClient<Input, Result>(
  scope: ClientScope,
  operation: string,
  requestType: Encoder<Input>,
  responseType: Decoder<Result>,
  request: Input,
): Promise<Result> {
  const payload = Array.from(requestType.encode(request).finish());
  const reply = await invokeClient<number[]>(scope, "desktop_client_call", {
    operation,
    payload,
  });
  return responseType.decode(Uint8Array.from(reply));
}

export function wireTime(
  value: { seconds: bigint; nanos: number } | undefined,
): number {
  if (!value) throw new Error("The server returned no timestamp.");
  return Number(value.seconds) * 1_000 + Math.floor(value.nanos / 1_000_000);
}

export function accountWatch(scope: ClientScope): Watch {
  return async (signal, accept) => {
    const id = crypto.randomUUID();
    const events = new Channel<Change>(accept);
    const close = (): void => {
      void invoke("desktop_client_unwatch", { id }).catch(() => undefined);
    };
    signal.addEventListener("abort", close, { once: true });
    try {
      const { requireSignIn, ...nativeScope } = scope;
      await invoke("desktop_client_watch", {
        scope: nativeScope,
        events,
        id,
      }).catch((error: unknown) => {
        if (
          !signal.aborted &&
          connectionErrorKind(error) === "sign_in_required"
        )
          requireSignIn?.();
        throw error;
      });
    } finally {
      signal.removeEventListener("abort", close);
    }
  };
}
