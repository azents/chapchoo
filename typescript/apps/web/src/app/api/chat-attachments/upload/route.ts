import {
  privateAttachmentFailure,
  privateResponse,
  writableRejection,
} from "@chapchoo/web-core/boundary";
import { uploadChatAttachment } from "@chapchoo/web-core/rpc";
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
    conversationId: id.optional(),
    displayName: z.string().min(1).max(1024),
    declaredBytes: z
      .string()
      .regex(/^(0|[1-9][0-9]{0,9})$/)
      .transform((value) => BigInt(value)),
  })
  .strict();

export async function POST(request: Request): Promise<Response> {
  const config = getConfig();
  const rejection = writableRejection(request, config);
  if (rejection) {
    return rejection;
  }
  const backend = getBackend(config);
  const { session } = createContext(request, config, backend);
  const parsed = scope.safeParse(
    Object.fromEntries(new URL(request.url).searchParams),
  );
  if (!parsed.success || request.body === null) {
    return privateResponse(new Response(null, { status: 400 }), session);
  }
  const limit = 25n * 1024n * 1024n;
  const header = parsed.data;
  if (header.declaredBytes > limit) {
    return privateResponse(
      Response.json(
        { reason: "DOMAIN_REASON_ATTACHMENT_FILE_BYTES" },
        { status: 413 },
      ),
      session,
    );
  }
  const body = request.body;
  try {
    const receipt = await session.authenticated((token) =>
      uploadChatAttachment(
        backend.chatAttachments,
        { ...header, conversationId: header.conversationId ?? "" },
        body,
        token,
        request.signal,
      ),
    );
    return privateResponse(Response.json(receipt, { status: 201 }), session);
  } catch (error) {
    return privateAttachmentFailure(error, session);
  }
}
