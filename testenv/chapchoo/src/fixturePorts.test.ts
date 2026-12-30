import assert from "node:assert/strict";
import test from "node:test";
import { fixturePorts } from "./fixturePorts.ts";

void test("Redis cannot take a port already selected for a web or API listener", async () => {
  const candidates = [41001, 41002, 41525, 41004, 41525, 41002, 41005];
  let index = 0;
  const ports = await fixturePorts(() => {
    const port = candidates[index++];
    assert.ok(port);
    return Promise.resolve(port);
  });
  assert.deepEqual(ports, {
    general: 41001,
    admin: 41002,
    generalWeb: 41525,
    adminWeb: 41004,
    redis: 41005,
  });
});

void test("port exhaustion fails before service startup", async () => {
  await assert.rejects(
    fixturePorts(() => Promise.resolve(41525)),
    /five distinct fixture ports/,
  );
});
