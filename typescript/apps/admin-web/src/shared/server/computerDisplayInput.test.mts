import assert from "node:assert/strict";
import { test } from "node:test";
import {
  computerDisplayPatch,
  computerDisplayUpdate,
} from "./computerDisplayInput.ts";

await test("maps positive milliseconds and explicit clear to separate wire actions", () => {
  const revision = 2n;
  assert.deepEqual(
    computerDisplayPatch(
      computerDisplayUpdate.parse({
        expectedRevision: revision,
        edit: { action: "set", milliseconds: 9_223_372_036_854_775_807n },
      }),
    ),
    { expectedRevision: revision, setMs: 9_223_372_036_854_775_807n },
  );
  assert.deepEqual(
    computerDisplayPatch(
      computerDisplayUpdate.parse({
        expectedRevision: revision,
        edit: { action: "clear" },
      }),
    ),
    { expectedRevision: revision, clear: {} },
  );
  for (const edit of [
    null,
    { action: "set", milliseconds: 0n },
    { action: "set", milliseconds: 9_223_372_036_854_775_808n },
    { action: "clear", milliseconds: 2n },
  ]) {
    assert.equal(
      computerDisplayUpdate.safeParse({ expectedRevision: revision, edit })
        .success,
      false,
    );
  }
});
