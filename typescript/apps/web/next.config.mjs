import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  PHASE_DEVELOPMENT_SERVER,
  PHASE_PRODUCTION_SERVER,
} from "next/constants.js";

/** @returns {Promise<import("next").NextConfig>} */
export default async function nextConfig(phase) {
  const shared = {
    reactStrictMode: true,
    transpilePackages: ["@chapchoo/chat", "@chapchoo/ui", "@chapchoo/web-core"],
    serverExternalPackages: ["@grpc/grpc-js"],
    allowedDevOrigins: ["127.0.0.1"],
  };
  if (phase === PHASE_PRODUCTION_SERVER) {
    const { getConfig } = await import("./src/config/index.ts");
    return { ...shared, assetPrefix: getConfig().basePath };
  }
  const { default: createNextIntlPlugin } = await import("next-intl/plugin");
  // Copy files into the physical package. Writing below the pnpm link can
  // create a directory before the standalone tracer installs the link.
  const nextRoot = dirname(
    fileURLToPath(import.meta.resolve("next/package.json")),
  );
  const { getWebpackCacheRoot } = await import("./src/config/index.ts");
  const cacheRoot = getWebpackCacheRoot();
  const development = {};
  if (phase === PHASE_DEVELOPMENT_SERVER) {
    const { getConfig } = await import("./src/config/index.ts");
    development.basePath = getConfig().basePath;
  }
  return createNextIntlPlugin("./src/i18n/request.ts")({
    ...shared,
    ...development,
    ...(cacheRoot ? { experimental: { cpus: 2 } } : {}),
    webpack(config, { isServer }) {
      if (!isServer && phase !== PHASE_DEVELOPMENT_SERVER) {
        config.output.publicPath = "auto";
      }
      if (cacheRoot && config.cache?.type === "filesystem") {
        config.cache.cacheDirectory = resolve(cacheRoot, "web");
        config.cache.compression = "gzip";
      }
      return config;
    },
    output: "standalone",
    outputFileTracingRoot: resolve(import.meta.dirname, "../../.."),
    outputFileTracingIncludes: {
      // Standalone output merges all route traces. Include the shared server
      // once through the always-dynamic Node health route.
      "/health": [
        "./server.mjs",
        "./next.config.mjs",
        "./src/config/index.ts",
        "./node_modules/@chapchoo/web-core/package.json",
        "./node_modules/@chapchoo/web-core/dist/config.js",
        `${relative(import.meta.dirname, nextRoot)}/**/*`,
      ],
    },
  });
}
