import assert from "node:assert/strict";
import test from "node:test";
import { TRPCClientError } from "@trpc/client";
import { requestError, retryTransientRead } from "./request-error.ts";

void test("request failures distinguish a missing response, a server failure and rejection", () => {
  assert.equal(requestError(new TRPCClientError("Fetch failed")), "connection");
  assert.equal(requestError(new Error("Client programming error")), "server");
  for (const [code, expected] of [
    ["SERVICE_UNAVAILABLE", "connection"],
    ["TIMEOUT", "connection"],
    ["INTERNAL_SERVER_ERROR", "server"],
    ["FORBIDDEN", "rejected"],
    ["CONFLICT", "rejected"],
  ]) {
    const error = new TRPCClientError("Sanitized", {
      result: { error: { code: -32603, message: "Sanitized", data: { code } } },
    });
    assert.equal(requestError(error), expected);
  }
});

void test("transient reads retry within a bounded attempt count", () => {
  const offline = new TRPCClientError("Fetch failed");
  const denied = new TRPCClientError("Access denied", {
    result: {
      error: {
        code: -32603,
        message: "Access denied",
        data: { code: "FORBIDDEN" },
      },
    },
  });
  assert.equal(retryTransientRead(0, offline), true);
  assert.equal(retryTransientRead(1, offline), true);
  assert.equal(retryTransientRead(2, offline), false);
  assert.equal(retryTransientRead(0, denied), false);
});
