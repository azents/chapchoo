import { conversationStatus } from "@chapchoo/chat/chatStatus";
import { computerAttachmentPower } from "@chapchoo/web-core/computer-observation";
import { computerOperation } from "@chapchoo/web-core/computer-messages";
import type { ConversationControls } from "./types";
import type { ChatStatusView } from "@chapchoo/chat/chatStatus";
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
    computer.phase === "completed" &&
    (computer.kind === "local" || computer.intent === "running") &&
    computerAttachmentPower(computer, stale) === "running" &&
    header.state === "ready" &&
    header.foreground === "working" &&
    !records.some(
      (record) =>
        record.kind === "request" && record.responder && !record.answer,
    ) &&
    (stop === "idle" || stop === "rejected")
  );
}

/** Retained presentation never restores current power or native effect authority. */
export function chatStatus({
  computer,
  activity,
  foreground,
  read,
  stale,
  workspaceMaintenance,
  codexLaunchFailure,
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
  workspaceMaintenance?: boolean;
  codexLaunchFailure?: ConversationHeader["codexLaunchFailure"];
  computerCopy: ComputerCopy;
  activityLabel: (value: ConversationActivity) => string;
  progress?: ChatProgress;
  progressLabel: (value: ChatProgress) => string;
  waitingForInput?: boolean;
  withdrawing?: boolean;
}): ChatStatusView {
  if (workspaceMaintenance)
    return { label: computerCopy.workspaceMaintenance, refreshing: false };
  if (
    computer.kind === "local" &&
    !stale &&
    computer.connector !== "connected"
  ) {
    return { label: computerCopy.macOffline, refreshing: false };
  }
  if (computer.phase !== "completed") {
    if (computer.phase === "blocked") {
      return { label: "", refreshing: false };
    }
    if (computer.intent === "running") {
      if (computer.operation === "restart" || computer.phase === "retiring") {
        return { label: computerCopy.checkingRestart, refreshing: false };
      }
      if (computer.operation === "create" || computer.operation === "start") {
        return { label: computerCopy.starting, refreshing: false };
      }
    }
    if (computer.operation === "stop") {
      return { label: computerCopy.retiring, refreshing: false };
    }
    return {
      label: computerOperation(computer, computerCopy).label,
      refreshing: false,
    };
  }
  if (computer.kind === "cloud" && computer.power === "stopped") {
    return { label: computerCopy.stopped, refreshing: false };
  }
  const refreshing =
    stale ||
    read !== "ready" ||
    (computer.kind === "cloud" && computer.power === "unknown") ||
    computer.connector !== "connected";
  return conversationStatus({
    activity,
    foreground,
    refreshing,
    showIssue: !stale && read === "ready",
    codexLaunchFailure,
    activityLabel,
    progress,
    progressLabel,
    waitingForInput,
    withdrawing,
    workingAllowed: computer.kind === "local" || computer.intent === "running",
  });
}
