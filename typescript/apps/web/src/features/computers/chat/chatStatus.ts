import { computerOperation } from "@chapchoo/web-core/computer-messages";
import type { ConversationControls } from "./types";
import type { ComputerView } from "@chapchoo/web-core/computer";
import type { ComputerCopy } from "@chapchoo/web-core/computer-messages";
import type { ConversationActivity } from "@chapchoo/web-core/conversation-activity";
import type {
  ChatProgress,
  ConversationHeader,
  ConversationRecord,
} from "@chapchoo/web-core/conversation-types";

/** Animate only current, positively observed native work. */
export function chatThinking({
  computer,
  header,
  records,
  read,
  stale,
  authorized,
  stop,
}: {
  computer: ComputerView;
  header: ConversationHeader;
  records: readonly ConversationRecord[];
  read: ConversationControls["read"];
  stale: boolean;
  authorized: boolean;
  stop: ConversationControls["stop"];
}): boolean {
  return (
    authorized &&
    !stale &&
    read === "ready" &&
    computer.intent === "running" &&
    computer.phase === "completed" &&
    computer.power === "running" &&
    computer.connector === "connected" &&
    header.state === "ready" &&
    header.foreground === "working" &&
    !records.some(
      (record) =>
        record.kind === "request" && record.responder && !record.answer,
    ) &&
    (stop === "idle" || stop === "rejected")
  );
}

export interface ChatStatusView {
  label: string;
  refreshing: boolean;
}

/** Retained presentation never restores current power or native effect authority. */
export function chatStatus({
  computer,
  activity,
  foreground,
  read,
  stale,
  error,
  computerCopy,
  activityLabel,
  progress,
  progressLabel,
  waitingForInput = false,
  withdrawing = false,
}: {
  computer: ComputerView;
  activity: ConversationActivity;
  foreground: ConversationHeader["foreground"];
  read: "ready" | "loading" | "error";
  stale: boolean;
  error?: string | null;
  computerCopy: ComputerCopy;
  activityLabel: (value: ConversationActivity) => string;
  progress?: ChatProgress;
  progressLabel: (value: ChatProgress) => string;
  waitingForInput?: boolean;
  withdrawing?: boolean;
}): ChatStatusView {
  if (error && !stale) {
    return { label: error, refreshing: false };
  }
  if (computer.phase !== "completed") {
    if (computer.phase !== "blocked" && computer.intent === "running") {
      if (computer.operation === "restart" || computer.phase === "retiring") {
        return { label: computerCopy.checkingRestart, refreshing: false };
      }
      if (computer.operation === "create" || computer.operation === "start") {
        return { label: computerCopy.starting, refreshing: false };
      }
    }
    if (computer.phase !== "blocked" && computer.operation === "stop") {
      return { label: computerCopy.retiring, refreshing: false };
    }
    return {
      label: computerOperation(computer, computerCopy).label,
      refreshing: false,
    };
  }
  if (computer.power === "stopped") {
    return { label: computerCopy.stopped, refreshing: false };
  }
  const refreshing =
    stale ||
    read !== "ready" ||
    computer.power === "unknown" ||
    computer.connector !== "connected";
  if (!refreshing && waitingForInput) {
    return { label: activityLabel("requiresAction"), refreshing: false };
  }
  if (foreground === "working") {
    if (refreshing || withdrawing || computer.intent !== "running") {
      return { label: "", refreshing: refreshing && !withdrawing };
    }
    return {
      label: progress ? progressLabel(progress) : "",
      refreshing: !progress,
    };
  }
  if (foreground !== "unavailable") {
    return { label: activityLabel(foreground), refreshing };
  }
  if (activity !== "unavailable") {
    const failure = [
      "startFailed",
      "sourceUnavailable",
      "retirementUnknown",
      "deliveryFailed",
      "deliveryUnconfirmed",
      "authenticationRequired",
    ].includes(activity);
    return {
      label: activityLabel(activity),
      refreshing: !failure && (refreshing || activity === "starting"),
    };
  }
  // Initial absence supplies no previous state to invent a label from.
  return { label: "", refreshing: true };
}
