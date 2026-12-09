import type { RequestError } from "@chapchoo/chat/types";

export function chatRequestError(failure: unknown): RequestError {
  switch (failure) {
    case "access_denied":
    case "invalid_input":
    case "not_found":
    case "conflict":
    case "stop_rejected":
    case "local_codex_missing":
    case "local_codex_incompatible":
    case "attachment_file_bytes":
    case "attachment_message_bytes":
    case "attachment_count":
      return "rejected";
    case "runtime":
    case "keychain":
      return "server";
    default:
      return "connection";
  }
}
