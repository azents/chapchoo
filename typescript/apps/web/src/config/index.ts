/* eslint-disable check-file/no-index -- This defining module is the required environment boundary, not a barrel. */
import {
  isLoopback,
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
  const config = webConfig("general", {
    publicUrl: process.env.CHAPCHOO_PUBLIC_URL ?? "http://localhost:3003",
    bindHost: process.env.CHAPCHOO_WEB_HOST ?? "127.0.0.1",
    backendUrl: process.env.CHAPCHOO_BACKEND_URL ?? "",
  });
  return config;
}

export function getListener(): { host: string; port: number } {
  const config = getConfig();
  const port = Number(process.env.PORT ?? "3003");
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error("Invalid web listener port");
  }
  return { host: config.bindHost, port };
}

export function getNavigationConfig(): { adminUrl: string | null } {
  return { adminUrl: webDestination(process.env.CHAPCHOO_ADMIN_WEB_URL) };
}

export function desktopClientOrigin(
  advertised: string | null,
  installation: string,
): string | null {
  if (!advertised || !URL.canParse(advertised) || !URL.canParse(installation)) {
    return null;
  }
  const api = new URL(advertised);
  const web = new URL(installation);
  if (
    api.pathname !== "/" ||
    api.username ||
    api.password ||
    api.href !== `${api.origin}/`
  ) {
    return null;
  }
  if (web.protocol === "https:" && api.protocol === "https:") {
    return api.origin;
  }
  const loopback =
    web.protocol === "http:" &&
    api.protocol === "http:" &&
    isLoopback(web.hostname) &&
    isLoopback(api.hostname);
  return loopback ? api.origin : null;
}

export function getDesktopClientOrigin(): string | null {
  return desktopClientOrigin(
    process.env.CHAPCHOO_DESKTOP_CLIENT_API_URL ?? null,
    process.env.CHAPCHOO_PUBLIC_URL ?? "http://localhost:3003",
  );
}

export function getDesktopControlOrigin(): string | null {
  return desktopClientOrigin(
    process.env.CHAPCHOO_DESKTOP_CONTROL_API_URL ?? null,
    process.env.CHAPCHOO_PUBLIC_URL ?? "http://localhost:3003",
  );
}

/** Safe server-to-provider values; private endpoints stay on the Node side. */
export function getPublicConfig(): { publicBasePath: string } {
  return {
    publicBasePath: publicWebConfig({
      publicUrl: process.env.CHAPCHOO_PUBLIC_URL ?? "http://localhost:3003",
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
