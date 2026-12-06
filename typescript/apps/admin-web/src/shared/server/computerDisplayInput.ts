import { z } from "zod";

const maxI64 = 9_223_372_036_854_775_807n;

export const computerDisplayUpdate = z.strictObject({
  expectedRevision: z.bigint().nonnegative().max(maxI64),
  edit: z.discriminatedUnion("action", [
    z.strictObject({
      action: z.literal("set"),
      milliseconds: z.bigint().positive().max(maxI64),
    }),
    z.strictObject({ action: z.literal("clear") }),
  ]),
});

export function computerDisplayPatch(
  input: z.infer<typeof computerDisplayUpdate>,
) {
  return {
    expectedRevision: input.expectedRevision,
    ...(input.edit.action === "set"
      ? { setMs: input.edit.milliseconds }
      : { clear: {} }),
  };
}
