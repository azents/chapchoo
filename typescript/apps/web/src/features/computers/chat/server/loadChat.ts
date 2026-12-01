import "server-only";
import {
  conversationApi,
  conversationHeader,
  readConversationActivity,
} from "@chapchoo/web-core/conversation";
import {
  conversationMessageApi,
  readConversationMessages,
} from "@chapchoo/web-core/conversation-messages";
import { isRecoverablePageReadFailure } from "@chapchoo/web-core/page-read";
import { getConfig } from "@/config";
import { getBackend } from "@/shared/server/backend";
import { readPageScope } from "@/shared/server/identity";
import { loadAgents } from "../../server/loadAgents";
import type { ChatInput } from "../types";

export async function loadChat(
  agentHandle: string,
  teamHandle: string,
): Promise<Omit<ChatInput, "basePath">> {
  const initial = await loadAgents(agentHandle, "", teamHandle);
  if (initial.type !== "detail") {
    throw new Error("Chat requires an admitted Agent");
  }
  const scope = await readPageScope();
  const backend = getBackend(getConfig());
  const agentId = initial.agent.id;
  const [activity, messages] = await Promise.all([
    scope
      .read((token) =>
        readConversationActivity(
          conversationApi(backend.conversations, token),
          {
            agentId,
          },
        ),
      )
      .catch((error: unknown) => {
        if (!isRecoverablePageReadFailure(error)) {
          throw error;
        }
        return null;
      }),
    scope
      .read((token) =>
        readConversationMessages(
          conversationMessageApi(backend.conversations, token),
          { agentId, window: { type: "latest" } },
        ),
      )
      .catch((error: unknown) => {
        if (!isRecoverablePageReadFailure(error)) {
          throw error;
        }
        return null;
      }),
  ]);
  // An unavailable activity read is not evidence that there is no conversation.
  // Keep the admission target authoritative even before either read recovers.
  const region =
    activity ??
    (await scope.read(async (token) => ({
      header: conversationHeader(
        agentId,
        await conversationApi(backend.conversations, token).current({
          agentId,
        }),
      ),
      records: [],
      renderedAt: Date.now(),
    })));
  return {
    initial,
    initialConversation: region,
    initialMessages: messages ?? {
      agentId,
      conversationId: region.header.conversationId,
      messages: [],
      window: { type: "latest" },
      through: 0n,
      renderedAt: region.renderedAt,
    },
    initialReadErrors: { activity: !activity, messages: !messages },
  };
}
