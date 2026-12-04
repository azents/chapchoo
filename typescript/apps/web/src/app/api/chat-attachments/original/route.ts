import {
  privateAttachmentFailure,
  privateResponse,
} from "@chapchoo/web-core/boundary";
import { openChatOriginal } from "@chapchoo/web-core/rpc";
import { z } from "zod";
import { getConfig } from "@/config/index";
import { getBackend } from "@/shared/server/backend";
import { createContext } from "@/shared/server/context";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const id = z.string().min(1).max(128);
const scope = z
  .object({ agentId: id, conversationId: id, messageId: id, attachmentId: id })
  .strict();
const raster = new Set(["image/png", "image/jpeg", "image/webp", "image/gif"]);

async function read(request: Request, probe: boolean): Promise<Response> {
  const config = getConfig();
  const backend = getBackend(config);
  const { session } = createContext(request, config, backend);
  const parsed = scope.safeParse(
    Object.fromEntries(new URL(request.url).searchParams),
  );
  if (!parsed.success) {
    return privateResponse(new Response(null, { status: 400 }), session);
  }
  const { agentId, conversationId, messageId, attachmentId } = parsed.data;
  try {
    const { first, body } = await session.authenticated((token) =>
      openChatOriginal(
        backend.chatAttachments,
        { scope: { agentId, conversationId }, messageId, attachmentId, probe },
        token,
        request.signal,
      ),
    );
    if (first.confirmedMissing) {
      return privateResponse(
        new Response(null, {
          status: 404,
          headers: { "X-Chapchoo-Attachment": "missing" },
        }),
        session,
      );
    }
    const inline = raster.has(first.rasterContentType);
    const filename = encodeURIComponent(first.displayName).replace(
      /[!'()*]/g,
      (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`,
    );
    return privateResponse(
      new Response(body, {
        headers: {
          "Content-Type": inline
            ? first.rasterContentType
            : "application/octet-stream",
          "Content-Length": first.sizeBytes.toString(),
          "Content-Disposition": `${inline ? "inline" : "attachment"}; filename="file"; filename*=UTF-8''${filename}`,
          "Content-Security-Policy": "default-src 'none'; sandbox",
          "Cross-Origin-Resource-Policy": "same-origin",
          "X-Content-Type-Options": "nosniff",
        },
      }),
      session,
    );
  } catch (error) {
    return privateAttachmentFailure(error, session);
  }
}

export const GET = (request: Request) => read(request, false);
export const HEAD = (request: Request) => read(request, true);
