import assert from "node:assert/strict";
import { test } from "node:test";
import { conversationActivity } from "../dist/conversation-activity.js";
import { inputPreparation } from "../dist/conversation.js";

const header = {
  agentId: "agent",
  conversationId: "conversation",
  state: "notStarted",
  foreground: "unavailable",
  savedAuthenticationId: "auth",
};

test("native activity distinguishes absence, authentication and preparation", () => {
  assert.equal(conversationActivity(header), "notStarted");
  assert.equal(
    conversationActivity({ ...header, state: "ready" }),
    "unavailable",
  );
  assert.equal(
    conversationActivity({ ...header, state: "loading" }),
    "starting",
  );
  assert.equal(
    conversationActivity({ ...header, startup: { type: "preparing" } }),
    "starting",
  );
  assert.equal(
    conversationActivity({ ...header, savedAuthenticationId: undefined }),
    "authenticationRequired",
  );
});

test("connection startup failure takes precedence over capture loading", () => {
  assert.equal(
    conversationActivity({
      ...header,
      state: "loading",
      startup: { type: "failed", reason: "sourceUnavailable" },
    }),
    "sourceUnavailable",
  );
});

test("fresh native observations win over historical failures and missing saved selection", () => {
  for (const foreground of ["idle", "working", "requiresAction"]) {
    assert.equal(
      conversationActivity({
        ...header,
        foreground,
        savedAuthenticationId: undefined,
        startup: { type: "failed", reason: "nativeRejected" },
        state: "ready",
      }),
      foreground,
    );
  }
});

test("typed setup decoding retains reported facts without guessing token or network causes", () => {
  for (const [failed, reason] of [
    [1, "notAdmitted"],
    [2, "launchFailed"],
    [3, "nativeRejected"],
    [4, "sourceUnavailable"],
    [5, "retirementUnknown"],
  ]) {
    assert.deepEqual(
      inputPreparation({ acceptance: {}, preparation: { failed } }),
      { type: "failed", reason },
    );
  }
  assert.equal(inputPreparation({ preparation: { failed: 3 } }), undefined);
  assert.equal(inputPreparation({ acceptance: {} }), undefined);
  assert.deepEqual(
    inputPreparation({
      acceptance: {},
      preparation: { possibleForwarding: {} },
    }),
    { type: "preparing" },
  );
  assert.deepEqual(
    inputPreparation({ acceptance: {}, preparation: { sessionReady: {} } }),
    { type: "ready" },
  );
  assert.throws(() =>
    inputPreparation({ acceptance: {}, preparation: { failed: 99 } }),
  );
});
