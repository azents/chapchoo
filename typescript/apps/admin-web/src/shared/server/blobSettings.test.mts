import assert from "node:assert/strict";
import test from "node:test";
import { blobPatch, blobUpdate, blobView } from "./blobSettings";

await test("Blob patch uses explicit actions and rejects ambiguous edits", () => {
  const set = {
    field: "endpoint",
    action: "set",
    value: "https://storage.example.invalid",
  };
  const clear = { field: "sessionToken", action: "clear" };
  assert.deepEqual(
    blobPatch(blobUpdate.parse({ expectedRevision: 9n, edits: [set, clear] })),
    {
      expectedRevision: 9n,
      edits: [
        { field: 1, set: set.value },
        { field: 7, clear: {} },
      ],
    },
  );
  for (const edits of [
    [set, set],
    [{ ...clear, value: "" }],
    [{ ...set, value: null }],
  ]) {
    assert.equal(
      blobUpdate.safeParse({ expectedRevision: 9n, edits }).success,
      false,
    );
  }
});

await test("Blob browser projection strips credential values and honors override locks", () => {
  const fields = Array.from({ length: 8 }, (_, index) => ({
    field: index + 1,
    source: index === 0 ? 3 : 2,
    writable: true,
    configured: true,
    savedAtMs: 1n,
    value: index === 0 ? "https://storage.example.invalid" : "fixture-canary",
  }));
  const result = blobView({ revision: 1n, fields });
  assert.equal(result.locationBound, void 0);
  assert.equal(
    blobView({ revision: 1n, fields, locationBound: false }).locationBound,
    false,
  );
  assert.equal(
    blobView({ revision: 1n, fields, locationBound: true }).locationBound,
    true,
  );
  const endpoint = result.fields.find((item) => item.name === "endpoint");
  assert.ok(endpoint);
  assert.equal(endpoint.writable, false);
  assert.equal(endpoint.value, "https://storage.example.invalid");
  const secrets = result.fields.filter((item) => item.secret);
  assert.equal(secrets.length, 3);
  assert.ok(secrets.every((item) => item.value === void 0 && item.configured));
  const unknown = blobView({
    revision: 1n,
    fields: fields.map((item) => ({ ...item, source: 0 })),
  });
  assert.ok(
    unknown.fields.every(
      (item) =>
        item.ownershipUnknown &&
        !item.writable &&
        !item.configured &&
        item.value === void 0,
    ),
  );
});
