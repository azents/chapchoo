import { TRPCClientError } from "@trpc/client";

export type RequestError = "connection" | "server" | "rejected";

export function requestCode(error: unknown): unknown {
  const data: unknown = error instanceof TRPCClientError ? error.data : null;
  return data !== null && typeof data === "object" && "code" in data
    ? data.code
    : null;
}

export function requestReason(error: unknown): unknown {
  const data: unknown = error instanceof TRPCClientError ? error.data : null;
  return data !== null && typeof data === "object" && "reason" in data
    ? data.reason
    : null;
}

/** Classifies the request itself, never the result of the operation it asked for. */
export function requestError(error: unknown): RequestError {
  if (!(error instanceof TRPCClientError)) {
    return "server";
  }
  switch (requestCode(error)) {
    case null:
    case "UNAVAILABLE":
    case "SERVICE_UNAVAILABLE":
    case "TIMEOUT":
    case "GATEWAY_TIMEOUT":
    case "BAD_GATEWAY":
      return "connection";
    case "BAD_REQUEST":
    case "UNAUTHORIZED":
    case "FORBIDDEN":
    case "NOT_FOUND":
    case "CONFLICT":
    case "PRECONDITION_FAILED":
    case "TOO_MANY_REQUESTS":
      return "rejected";
    default:
      return "server";
  }
}

export function retryTransientRead(failures: number, error: unknown): boolean {
  return failures < 2 && requestError(error) === "connection";
}
