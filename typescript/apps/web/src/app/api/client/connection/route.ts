import { getDesktopClientOrigin } from "@/config/index";

export function GET(): Response {
  const clientApiUrl = getDesktopClientOrigin();
  const headers = { "Cache-Control": "no-store" };
  return clientApiUrl
    ? Response.json(
        { product: "chapchoo", version: 1, clientApiUrl },
        { headers },
      )
    : Response.json(
        { error: "Desktop Client is unavailable." },
        { status: 503, headers },
      );
}
