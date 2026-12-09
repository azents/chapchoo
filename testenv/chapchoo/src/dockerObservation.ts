import { setTimeout } from "node:timers/promises";

export interface NativeComputer {
  container: string;
  volume: string;
  daemon: string;
  user: string;
  noCopy: boolean;
}

interface ExecInspection {
  ContainerID: string;
  Running: boolean;
  ExitCode: number | null;
}

/** The attach stream can close before the daemon records the exec's exit. */
export async function confirmNativeExecExit(
  container: string,
  inspect: () => Promise<ExecInspection>,
  signal: AbortSignal,
): Promise<void> {
  for (;;) {
    signal.throwIfAborted();
    const result = await inspect();
    signal.throwIfAborted();
    if (result.ContainerID !== container) {
      throw new Error("Marker exec inspection returned a different container");
    }
    if (!result.Running) {
      if (result.ExitCode !== 0) {
        const code = Number.isSafeInteger(result.ExitCode)
          ? result.ExitCode
          : "unavailable";
        throw new Error(`Non-root saved marker operation failed: exit=${code}`);
      }
      return;
    }
    await setTimeout(25, undefined, { signal });
  }
}

/** Only fixture-defined literals may leave the private native diagnostic read. */
export function publicationStageEvidence(output: string): string {
  const stages = output.split(/\r?\n/);
  if (
    stages.length !== 2 ||
    stages.some(
      (stage) =>
        !/^(not-recorded|mcp-call-started|mcp-result-accepted|mcp-result-error|mcp-call-exception)$/.test(
          stage,
        ),
    )
  ) {
    throw new Error("Conversation fixture publication diagnostics are invalid");
  }
  return `publicationFirst=${stages[0]};publicationRefresh=${stages[1]}`;
}
/** A listed container may disappear before its bounded diagnostic inspection. */
export async function cleanupContainerInspection<T>(
  inspect: () => Promise<T>,
): Promise<T | null> {
  try {
    return await inspect();
  } catch (error) {
    if (
      typeof error === "object" &&
      error !== null &&
      "statusCode" in error &&
      error.statusCode === 404
    ) {
      return null;
    }
    throw error;
  }
}
type NativeStatus = "created" | "running" | "exited" | "removing";
interface NativeReadinessState {
  Status: string;
  Running: boolean;
  Dead: boolean;
  Paused: boolean;
  Restarting: boolean;
  Error: string;
}
/** Docker marks Dead during removal; that transition is not running readiness. */
export function nativeReadinessStatus(
  state: NativeReadinessState,
): NativeStatus {
  const status = state.Status;
  const admitted =
    status === "created" ||
    status === "running" ||
    status === "exited" ||
    status === "removing";
  if (
    !admitted ||
    state.Running !== (status === "running") ||
    (state.Dead && status !== "removing") ||
    state.Paused ||
    state.Restarting ||
    state.Error
  ) {
    throw new Error(
      `Native execution is not in an admitted readiness state: status=${admitted ? status : "unsupported"}, running=${state.Running}, dead=${state.Dead}, paused=${state.Paused}, restarting=${state.Restarting}, error=${Boolean(state.Error)}`,
    );
  }
  return status;
}
export type NativeObservation =
  | { type: "absent"; daemon: string; volume: string }
  | {
      type: "present";
      native: NativeComputer;
      status: NativeStatus;
    };

/** A gap is not success; only a different verified running ID is ready. */
export function runningSuccessor(
  previous: NativeComputer,
  observed: NativeObservation,
): NativeComputer | null {
  const identity = observed.type === "present" ? observed.native : observed;
  if (
    identity.daemon !== previous.daemon ||
    identity.volume !== previous.volume
  ) {
    throw new Error(
      "Replacement observation changed the original daemon or volume",
    );
  }
  if (
    observed.type === "absent" ||
    observed.native.container === previous.container ||
    observed.status === "created"
  ) {
    return null;
  }
  if (observed.status !== "running") {
    throw new Error("A successor is terminating before running readiness");
  }
  return observed.native;
}
