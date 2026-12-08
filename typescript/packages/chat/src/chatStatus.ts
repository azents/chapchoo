import type { ConversationActivity } from "@chapchoo/web-core/conversation-activity";
import type {
  ChatProgress,
  ConversationHeader,
} from "@chapchoo/web-core/conversation-types";

export interface ChatStatusView {
  label: string;
  refreshing: boolean;
  working?: true;
  issue?:
    | "authenticationRequired"
    | NonNullable<ConversationHeader["codexLaunchFailure"]>;
}

/** Current Codex evidence supplies the status in both hosted and local Chat. */
export function conversationStatus({
  activity,
  foreground,
  refreshing,
  showIssue,
  codexLaunchFailure,
  activityLabel,
  progress,
  progressLabel,
  waitingForInput,
  withdrawing,
  workingAllowed = true,
}: {
  activity: ConversationActivity;
  foreground: ConversationHeader["foreground"];
  refreshing: boolean;
  showIssue: boolean;
  codexLaunchFailure?: ConversationHeader["codexLaunchFailure"];
  activityLabel: (value: ConversationActivity) => string;
  progress?: ChatProgress;
  progressLabel: (value: ChatProgress) => string;
  waitingForInput: boolean;
  withdrawing: boolean;
  workingAllowed?: boolean;
}): ChatStatusView {
  if (!refreshing && waitingForInput) {
    return { label: activityLabel("requiresAction"), refreshing: false };
  }
  if (foreground === "working") {
    if (refreshing || withdrawing || !workingAllowed) {
      return { label: "", refreshing: refreshing && !withdrawing };
    }
    return progress
      ? { label: progressLabel(progress), refreshing: false, working: true }
      : { label: "", refreshing: true };
  }
  if (foreground === "idle") {
    return { label: "", refreshing };
  }
  if (foreground !== "unavailable") {
    return { label: activityLabel(foreground), refreshing };
  }
  if (showIssue) {
    if (activity === "authenticationRequired") {
      return {
        label: activityLabel(activity),
        refreshing: false,
        issue: "authenticationRequired",
      };
    }
    if (codexLaunchFailure) {
      return {
        label: activityLabel("startFailed"),
        refreshing: false,
        issue: codexLaunchFailure,
      };
    }
  }
  if (activity === "starting" || activity === "notStarted") {
    return {
      label: activityLabel(activity),
      refreshing: refreshing || activity === "starting",
    };
  }
  // Other failures belong to the operation that failed, not to the indicator.
  return { label: "", refreshing: refreshing || activity === "unavailable" };
}
