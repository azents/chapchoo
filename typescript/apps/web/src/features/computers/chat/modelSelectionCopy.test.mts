import assert from "node:assert/strict";
import test from "node:test";
import { modelSelectionCopy } from "./modelSelectionCopy.ts";

void test("permission option names use official Codex labels in every locale", () => {
  for (const locale of ["en-US", "ko-KR", "ja-JP", "fr-FR"]) {
    const { approveForMe, fullAccess, askForApproval } =
      modelSelectionCopy(locale);
    assert.deepEqual(
      [approveForMe, fullAccess, askForApproval],
      ["Approve for me", "Full access", "Ask for approval"],
      locale,
    );
  }
});
