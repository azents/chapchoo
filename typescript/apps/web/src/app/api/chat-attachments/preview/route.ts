import {
  privateAttachmentFailure,
  privateResponse,
} from "@chapchoo/web-core/boundary";
import { call } from "@chapchoo/web-core/rpc";
import { z } from "zod";
import { getConfig } from "@/config/index";
import { getBackend } from "@/shared/server/backend";
import { createContext } from "@/shared/server/context";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

const id = z.string().min(1).max(128);
const scope = z
  .object({
    agentId: id,
    conversationId: id,
    attachmentId: id,
    messageId: id.optional(),
  })
  .strict();

export async function GET(request: Request): Promise<Response> {
  const config = getConfig();
  const backend = getBackend(config);
  const { session } = createContext(request, config, backend);
  const parsed = scope.safeParse(
    Object.fromEntries(new URL(request.url).searchParams),
  );
  if (!parsed.success) {
    return privateResponse(new Response(null, { status: 400 }), session);
  }
  try {
    const { agentId, conversationId, attachmentId, messageId } = parsed.data;
    const preview = await session.authenticated((token) =>
      call(
        backend.chatAttachments.readPreview.bind(backend.chatAttachments),
        { scope: { agentId, conversationId }, attachmentId, messageId },
        token,
      ),
    );
    return privateResponse(
      new Response(new Uint8Array(preview.png), {
        headers: {
          "Content-Type": "image/png",
          "X-Content-Type-Options": "nosniff",
          "Cross-Origin-Resource-Policy": "same-origin",
        },
      }),
      session,
    );
  } catch (error) {
    return privateAttachmentFailure(error, session);
  }
}
