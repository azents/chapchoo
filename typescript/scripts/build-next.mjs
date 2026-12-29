import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";

const require = createRequire(resolve("package.json"));
const command = [
  process.execPath,
  require.resolve("next/dist/bin/next"),
  "build",
  "--webpack",
  ...process.argv.slice(2),
];

// Let Turbo schedule independent library tasks while only one Next compiler
// pool runs. The outer build lock owns the cache directory for this run.
const cache = process.env.CHAPCHOO_WEBPACK_CACHE;
if (
  process.platform === "darwin" &&
  process.env.CHAPCHOO_BUILD_CACHE_ACTIVE === "1" &&
  cache
) {
  command.unshift(
    "/usr/bin/lockf",
    "-k",
    join(dirname(cache), "next-build.lock"),
  );
}

const result = spawnSync(command[0], command.slice(1), { stdio: "inherit" });
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
