import {
  getDesktopClientOrigin,
  getDesktopControlOrigin,
} from "@/config/index";

export function GET(): Response {
  const clientApiUrl = getDesktopClientOrigin();
  const controlApiUrl = getDesktopControlOrigin();
  const headers = { "Cache-Control": "no-store" };
  return clientApiUrl
    ? Response.json(
        {
          product: "chapchoo",
          version: 1,
          clientApiUrl,
          ...(controlApiUrl ? { controlApiUrl } : {}),
        },
        { headers },
      )
    : Response.json(
        { error: "Desktop Client is unavailable." },
        { status: 503, headers },
      );
}
