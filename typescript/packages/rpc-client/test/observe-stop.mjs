import { Connectivity, Phase, Power } from "../dist/generated/computers.js";

export class ObservationDeadline extends Error {}

function enumName(type, value) {
  return Number.isInteger(value) && value >= 0
    ? (type[value] ?? "unknown")
    : "unknown";
}

export async function observeStop({ request, read, poll, ready, report }) {
  let stage = "request";
  let lastComputer;
  let blocked = false;
  try {
    await request();
    stage = "poll";
    await poll(
      async () => {
        stage = "read";
        const value = await read();
        lastComputer = value.computer;
        stage = "poll";
        return value;
      },
      (value) => {
        blocked = value.computer?.phase === Phase.PHASE_BLOCKED;
        return ready(value, Power.POWER_STOPPED);
      },
      "Stop completion",
    );
  } catch (error) {
    const { phase, power, management, connector, requestId } =
      lastComputer ?? {};
    const reason = blocked
      ? "blocked"
      : error instanceof ObservationDeadline
        ? "deadline"
        : "error";
    // The wrapper forwards only acceptance stdout. Never include error text
    // or raw response fields: they can carry fixture data.
    report(
      `Provider acceptance: Stop failed stage=${stage} reason=${reason} ` +
        `phase=${enumName(Phase, phase)} power=${enumName(Power, power)} ` +
        `management=${enumName(Connectivity, management)} ` +
        `connector=${enumName(Connectivity, connector)} ` +
        `stopObserved=${requestId === "stop"}`,
    );
    throw error;
  }
}
