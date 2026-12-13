import { z } from "zod";
import type { Change } from "@chapchoo/chat/changes";

const frame = z
  .object({
    scope: z.enum(["ready", "account", "catalog", "agent", "chat"]),
    agentIds: z.array(z.string().min(1).max(128)).max(256),
  })
  .strict()
  .refine(
    (change) =>
      (change.scope === "agent" || change.scope === "chat") ===
      change.agentIds.length > 0,
  );

export async function readChanges(
  response: Response,
  accept: (change: Change) => void,
): Promise<void> {
  if (!response.ok || !response.body) {
    return;
  }
  const reader = response.body
    .pipeThrough(new TextDecoderStream("utf-8", { fatal: true }))
    .getReader();
  let buffer = "";
  try {
    for (;;) {
      const part = await reader.read();
      if (part.done) {
        return;
      }
      buffer += part.value;
      let end = buffer.indexOf("\n");
      while (end >= 0) {
        if (end > 65536) {
          return;
        }
        accept(frame.parse(JSON.parse(buffer.slice(0, end))));
        buffer = buffer.slice(end + 1);
        end = buffer.indexOf("\n");
      }
      if (buffer.length > 65536) {
        return;
      }
    }
  } finally {
    await reader.cancel();
  }
}
