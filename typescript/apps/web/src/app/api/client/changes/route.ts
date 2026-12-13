import {
  privateAttachmentFailure,
  privateResponse,
  writableRejection,
} from "@chapchoo/web-core/boundary";
import { watchChanges } from "@chapchoo/web-core/rpc";
import { getConfig } from "@/config/index";
import { getBackend } from "@/shared/server/backend";
import { createContext } from "@/shared/server/context";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function POST(request: Request): Promise<Response> {
  const config = getConfig();
  const rejection = writableRejection(request, config);
  if (rejection) {
    return rejection;
  }
  const backend = getBackend(config);
  const { session } = createContext(request, config, backend);
  try {
    const response = await session.authenticated((token, user) => {
      if (user.id !== request.headers.get("x-chapchoo-account")) {
        return Promise.resolve(new Response(null, { status: 409 }));
      }
      return Promise.resolve(
        new Response(watchChanges(backend.changes, token, request.signal), {
          headers: {
            "Content-Type": "application/x-ndjson",
            "X-Accel-Buffering": "no",
            "X-Content-Type-Options": "nosniff",
            "Cross-Origin-Resource-Policy": "same-origin",
          },
        }),
      );
    });
    return privateResponse(response, session);
  } catch (error) {
    return privateAttachmentFailure(error, session);
  }
}
