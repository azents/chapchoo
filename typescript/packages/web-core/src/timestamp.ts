import type { Timestamp } from "@chapchoo/rpc-client/timestamp";

export function validTimestamp(
  value: Timestamp | null | undefined,
): value is Timestamp {
  return (
    value != null &&
    typeof value.seconds === "bigint" &&
    value.seconds >= -62135596800n &&
    value.seconds <= 253402300799n &&
    Number.isInteger(value.nanos) &&
    value.nanos >= 0 &&
    value.nanos < 1_000_000_000
  );
}

export function timestampValue(value: Timestamp): number {
  return Number(
    value.seconds * 1000n + BigInt(Math.floor(value.nanos / 1_000_000)),
  );
}
