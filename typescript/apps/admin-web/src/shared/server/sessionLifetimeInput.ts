import { z } from "zod";

const edit = z.discriminatedUnion("action", [
  z.strictObject({
    action: z.literal("set"),
    days: z.number().int().positive(),
  }),
  z.strictObject({ action: z.literal("clear") }),
]);

export const sessionLifetimeUpdate = z.strictObject({
  expectedRevision: z.bigint().nonnegative(),
  validity: edit.optional(),
  absolute: edit.optional(),
});

export function sessionLifetimeEdit(value?: z.infer<typeof edit>) {
  if (value === void 0) {
    return void 0;
  }
  return value.action === "clear"
    ? { clear: {} }
    : { days: BigInt(value.days) };
}
