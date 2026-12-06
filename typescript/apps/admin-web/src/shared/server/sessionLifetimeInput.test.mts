import assert from "node:assert/strict";
import test from "node:test";
import {
  sessionLifetimeEdit,
  sessionLifetimeUpdate,
} from "./sessionLifetimeInput";

await test("lifetime edits distinguish setting, clearing, and omission", () => {
  const input = sessionLifetimeUpdate.parse({
    expectedRevision: 7n,
    validity: { action: "set", days: 90 },
    absolute: { action: "clear" },
  });
  assert.equal(input.expectedRevision, 7n);
  assert.deepEqual(sessionLifetimeEdit(input.validity), { days: 90n });
  assert.deepEqual(sessionLifetimeEdit(input.absolute), { clear: {} });
  const unchanged = sessionLifetimeUpdate.parse({
    expectedRevision: 7n,
    absolute: { action: "clear" },
  });
  assert.equal(sessionLifetimeEdit(unchanged.validity), void 0);
});

await test("lifetime edits reject null, old bare days, and ambiguous actions", () => {
  for (const validity of [
    null,
    90,
    { action: "clear", days: 90 },
    { action: "set" },
    { action: "set", days: 0 },
    { action: "set", days: 1.5 },
  ]) {
    assert.equal(
      sessionLifetimeUpdate.safeParse({ expectedRevision: 7n, validity })
        .success,
      false,
    );
  }
});
