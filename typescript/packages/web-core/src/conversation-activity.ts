import type { ConversationHeader } from "./conversation-types.js";

export type ConversationActivity =
  | "idle"
  | "working"
  | "requiresAction"
  | "notStarted"
  | "authenticationRequired"
  | "starting"
  | "startFailed"
  | "sourceUnavailable"
  | "retirementUnknown"
  | "deliveryFailed"
  | "deliveryUnconfirmed"
  | "unavailable";

/** Project native activity independently of the outgoing message queue. */
export function conversationActivity(
  header: ConversationHeader,
): ConversationActivity {
  if (header.foreground !== "unavailable") return header.foreground;
  if (header.state === "notStarted" && !header.savedAuthenticationId)
    return "authenticationRequired";
  const preparation = header.startup;
  if (preparation?.type === "failed") {
    switch (preparation.reason) {
      case "sourceUnavailable":
        return "sourceUnavailable";
      case "retirementUnknown":
        return "retirementUnknown";
      default:
        return "startFailed";
    }
  }
  if (header.state === "loading" || preparation?.type === "preparing")
    return "starting";
  return header.state === "notStarted" ? "notStarted" : "unavailable";
}
