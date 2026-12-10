import { timestampValue, validTimestamp } from "./timestamp.js";
import type * as Wire from "@chapchoo/rpc-client/computers";
import type {
  BlockReason,
  ComputerStatus,
  ComputerView,
  Connection,
  LifecycleAction,
  Phase,
  Power,
} from "./computer.js";

/** A retained observation can display history without authorizing a new Send. */
export function computerChatSendAvailable(
  computer: ComputerView | undefined,
  stale: boolean,
): boolean {
  if (!computer || stale || computer.intent === "deleting") return false;
  if (computer.kind === "local") {
    return computer.connector === "connected";
  }
  return (
    computer.intent === "running" ||
    computer.actions.some((item) => item.action === "start" && item.available)
  );
}

export function computerAttachmentPower(
  computer: ComputerView | undefined,
  stale: boolean,
): "running" | "stopped" | "starting" | "unavailable" {
  if (!computer) return "unavailable";
  if (computer.kind === "local") {
    return computerChatSendAvailable(computer, stale)
      ? "running"
      : "unavailable";
  }
  if (!stale && computer.intent === "running" && computer.phase === "starting")
    return "starting";
  if (computer.power === "stopped") return "stopped";
  if (
    !stale &&
    computer.power === "running" &&
    computer.connector === "connected"
  )
    return "running";
  return "unavailable";
}
export function computerStatus(
  value: Wire.Computer | Wire.InventoryComputer,
  invalid: () => never,
): ComputerStatus {
  const label = <T extends string>(value: number, labels: readonly T[]): T =>
    labels[value - 1] ?? invalid();
  const time = value.powerObservedAt;
  return {
    operation: label<ComputerStatus["operation"]>(value.action, [
      "create",
      "start",
      "stop",
      "restart",
      "delete",
    ]),
    intent: label<ComputerStatus["intent"]>(value.desired, [
      "running",
      "stopped",
      "deleting",
    ]),
    power: label<Power>(value.power, ["running", "stopped", "unknown"]),
    lastKnownPower: label<Power>(value.lastKnownPower, [
      "running",
      "stopped",
      "unknown",
    ]),
    phase: label<Phase>(value.phase, [
      "accepted",
      "retiring",
      "starting",
      "deleting",
      "completed",
      "blocked",
      "uncertain",
    ]),
    management: label<Connection>(value.management, [
      "connected",
      "disconnected",
      "unknown",
    ]),
    connector: label<Connection>(value.connector, [
      "connected",
      "disconnected",
      "unknown",
    ]),
    saved: label<ComputerStatus["saved"]>(value.savedEnvironment, [
      "verified",
      "missing",
      "unknown",
    ]),
    observedAt:
      time === undefined
        ? null
        : validTimestamp(time)
          ? timestampValue(time)
          : invalid(),
  };
}
export function actionNumber(action: LifecycleAction): Wire.Action {
  switch (action) {
    case "start":
      return 2;
    case "stop":
      return 3;
    case "restart":
      return 4;
    case "delete":
      return 5;
  }
}

export function computerObservation(
  computer: Wire.Computer,
  invalid: () => never = () => {
    throw new Error("The Computer observation was invalid.");
  },
): ComputerView {
  if (
    !computer.requestId ||
    computer.requestId.length > 256 ||
    computer.actions.length > 4
  )
    return invalid();
  const label = <T extends string>(value: number, labels: readonly T[]): T =>
    labels[value - 1] ?? invalid();
  return {
    ...computerStatus(computer, invalid),
    kind: label<ComputerView["kind"]>(computer.kind, ["cloud", "local"]),
    requestId: computer.requestId,
    actions: computer.actions.map((item) => ({
      action: label<LifecycleAction>(item.action - 1, [
        "start",
        "stop",
        "restart",
        "delete",
      ]),
      available: item.available,
      reason:
        item.blockedReason === undefined
          ? null
          : label<BlockReason>(item.blockedReason, [
              "unsupported",
              "deleting",
              "conflicting",
              "managementUnavailable",
              "powerUnknown",
              "requiresStopped",
              "requiresRunning",
              "savedUnverified",
            ]),
    })),
    forceRemoveAvailable: computer.forceRemoveAvailable,
    startDelayed: computer.startDelayed,
    preparationRetryAvailable: computer.preparationRetryAvailable,
  };
}
