/* eslint-disable check-file/no-index -- This defining module is the required environment boundary, not a barrel. */
import {
  publicWebConfig,
  webConfig,
  webDestination,
} from "@chapchoo/web-core/config";
import type { WebConfig } from "@chapchoo/web-core/config";

// Next configuration executes in plain Node before its server-only aliases exist.
// All runtime consumers additionally carry the framework server-only marker.
if (typeof window !== "undefined") {
  throw new Error("Web server configuration is available only in Node.js");
}

export function getConfig(): WebConfig {
  const config = webConfig("admin", {
    publicUrl: process.env.CHAPCHOO_PUBLIC_URL ?? "http://localhost:3004",
    bindHost: process.env.CHAPCHOO_WEB_HOST ?? "127.0.0.1",
    backendUrl: process.env.CHAPCHOO_BACKEND_URL ?? "",
  });
  return config;
}

export function getListener(): { host: string; port: number } {
  const config = getConfig();
  const port = Number(process.env.PORT ?? "3004");
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error("Invalid web listener port");
  }
  return { host: config.bindHost, port };
}

export function getNavigationConfig(): { generalUrl: string | null } {
  return { generalUrl: webDestination(process.env.CHAPCHOO_GENERAL_WEB_URL) };
}

/** Safe server-to-provider values; private endpoints stay on the Node side. */
export function getPublicConfig(): { publicBasePath: string } {
  return {
    publicBasePath: publicWebConfig({
      publicUrl: process.env.CHAPCHOO_PUBLIC_URL ?? "http://localhost:3004",
      bindHost: process.env.CHAPCHOO_WEB_HOST ?? "127.0.0.1",
    }).basePath,
  };
}

/** Development Next owns basePath; the production custom mount owns it itself. */
export function getLoginRedirect(): string {
  return process.env.NODE_ENV === "development"
    ? "/login"
    : `${getPublicConfig().publicBasePath}/login`;
}

export function getWebpackCacheRoot(): string | null {
  return process.env.CHAPCHOO_WEBPACK_CACHE ?? null;
}
