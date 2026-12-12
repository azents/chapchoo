import assert from "node:assert/strict";
import test from "node:test";
import { readChanges } from "./changeStream.ts";
import type { Change } from "@chapchoo/chat/changes";

void test("change frames cross chunks and a partial final record never refreshes a reader", async () => {
  const ready: Change = { scope: "ready", agentIds: [] };
  const update: Change = { scope: "chat", agentIds: ["agent"] };
  const bytes = new TextEncoder().encode(
    [ready, update, update].map((hint) => JSON.stringify(hint)).join("\n"),
  );
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(bytes.slice(0, 11));
      controller.enqueue(bytes.slice(11));
      controller.close();
    },
  });
  const hints: Change[] = [];
  await readChanges(new Response(body), (hint) => hints.push(hint));
  assert.deepEqual(hints, [ready, update]);
});

void test("malformed targeted hints cannot become account-wide invalidations", async () => {
  for (const hint of [
    { scope: "agent", agentIds: [] },
    { scope: "account", agentIds: ["agent"] },
    { scope: "chat", agentIds: ["agent"], content: "unexpected" },
  ]) {
    const accepted: Change[] = [];
    await assert.rejects(
      readChanges(new Response(JSON.stringify(hint) + "\n"), (change) =>
        accepted.push(change),
      ),
    );
    assert.deepEqual(accepted, []);
  }
});

void test("an oversized unfinished change closes the upstream reader", async () => {
  let closed = false;
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(new Uint8Array(65537));
    },
    cancel() {
      closed = true;
    },
  });
  await readChanges(new Response(body), () => assert.fail("oversized hint"));
  assert.ok(closed);
});
