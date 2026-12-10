import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import test from "node:test";
import { desktopClientOrigin } from "./index.ts";

void test("publishes the configured Client origin independently of the installation mount", () => {
  assert.equal(
    desktopClientOrigin(
      "https://RPC.example.invalid:443/",
      "https://web.example.invalid/chapchoo",
    ),
    "https://rpc.example.invalid",
  );
  assert.equal(
    desktopClientOrigin("http://127.0.0.1:50051/", "http://localhost:3003/app"),
    "http://127.0.0.1:50051",
  );
  for (const invalid of [
    "https://rpc.example.invalid/rpc",
    "https://rpc.example.invalid/?token=removed",
    "https://rpc.example.invalid/#",
    "https://user@rpc.example.invalid/",
    "http://127.0.0.1:50051",
    "http://rpc.example.invalid",
  ]) {
    assert.equal(
      desktopClientOrigin(invalid, "https://web.example.invalid"),
      null,
    );
  }
});

void test("an unpublished descriptor never falls back to the private backend", () => {
  const config = new URL("./index.ts", import.meta.url).href;
  const script = `const{getDesktopClientOrigin}=await import(${JSON.stringify(config)});console.log(JSON.stringify(getDesktopClientOrigin()));`;
  const output = execFileSync(
    process.execPath,
    ["--experimental-strip-types", "--input-type=module", "-e", script],
    {
      encoding: "utf8",
      env: {
        NODE_ENV: "production",
        CHAPCHOO_PUBLIC_URL: "https://web.example.invalid",
        CHAPCHOO_BACKEND_URL: "http://backend.internal:50051",
      },
    },
  );
  assert.equal(JSON.parse(output), null);
});

void test("a published Control origin is explicit and independent of the Client origin", () => {
  const config = new URL("./index.ts", import.meta.url).href;
  const script = `const{getDesktopClientOrigin,getDesktopControlOrigin}=await import(${JSON.stringify(config)});console.log(JSON.stringify([getDesktopClientOrigin(),getDesktopControlOrigin()]));`;
  const output = execFileSync(
    process.execPath,
    ["--experimental-strip-types", "--input-type=module", "-e", script],
    {
      encoding: "utf8",
      env: {
        NODE_ENV: "production",
        CHAPCHOO_PUBLIC_URL: "https://web.example.invalid/chapchoo",
        CHAPCHOO_DESKTOP_CLIENT_API_URL: "https://client.example.invalid",
        CHAPCHOO_DESKTOP_CONTROL_API_URL: "https://control.example.invalid",
      },
    },
  );
  assert.deepEqual(JSON.parse(output), [
    "https://client.example.invalid",
    "https://control.example.invalid",
  ]);
});
