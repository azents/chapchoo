import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const turbo = fileURLToPath(import.meta.resolve("turbo"));
const command = [process.execPath, turbo, "run", ...process.argv.slice(2)];
if (
  process.platform === "darwin" &&
  !process.env.CI &&
  !process.env.CHAPCHOO_BUILD_CACHE_ACTIVE &&
  !process.env.TURBO_CACHE_DIR &&
  !process.env.CARGO_BUILD_BUILD_DIR &&
  !process.env.CARGO_TARGET_DIR &&
  spawnSync("zstd", ["--version"], { stdio: "ignore" }).status === 0
) {
  command.unshift(
    "python3",
    fileURLToPath(new URL("./build_cache.py", import.meta.url)),
    "web",
  );
}
const result = spawnSync(command[0], command.slice(1), { stdio: "inherit" });
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
