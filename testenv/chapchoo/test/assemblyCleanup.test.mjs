import assert from "node:assert/strict";
import { mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { Assembly } from "../dist/assembly.js";

test("owned cleanup retains its directory and reports only fixed failed stages in the headline", async (t) => {
  const directory = await mkdtemp(join(tmpdir(), "chapchoo-cleanup-"));
  t.after(() => rm(directory, { recursive: true, force: true }));
  // Construct without starting services; inject failures at the owned boundaries.
  const assembly = new Assembly(
    directory,
    { generalWeb: 1, adminWeb: 2 },
    null,
    { socket: "/unused-fixture.sock", image: "unused", controlHost: null },
    null,
  );
  const stop = t.mock.method(assembly.owner, "stopRunning", async () => {
    throw new Error("Synthetic shutdown detail");
  });
  const docker = t.mock.method(assembly.docker, "close", async () => {
    throw new Error("Synthetic Docker detail");
  });
  const reap = t.mock.method(assembly.owner, "stopAll", async () => {});

  await assert.rejects(assembly.close(), (error) => {
    assert.ok(error instanceof AggregateError);
    assert.equal(
      error.message,
      "Owned fixture cleanup failed; private directory retained; stages: Owned process shutdown, Docker fixture cleanup",
    );
    assert.deepEqual(
      error.errors.map((failure) => failure.message),
      [
        "Owned process shutdown: Synthetic shutdown detail",
        "Docker fixture cleanup: Synthetic Docker detail",
      ],
    );
    return true;
  });
  assert.equal(stop.mock.callCount(), 1);
  assert.equal(docker.mock.callCount(), 1);
  assert.equal(reap.mock.callCount(), 1);
  assert.deepEqual(await readdir(directory), []);
});
