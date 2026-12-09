import "server-only";
import { conversationHeader } from "@chapchoo/web-core/conversation";
import { readConversationMessages } from "@chapchoo/web-core/conversation-messages";
import {
  conversationApi,
  conversationMessageApi,
  readConversationInputTarget,
} from "@chapchoo/web-core/conversation-rpc";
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
  const [region, messages] = await Promise.all([
    scope
      .read(async (token) => {
        const current = await conversationApi(
          backend.conversations,
          token,
        ).current({
          agentId,
        });
        return {
          header: conversationHeader(agentId, current),
          records: [],
          renderedAt: Date.now(),
        };
      })
      .catch((error: unknown) => {
        if (!isRecoverablePageReadFailure(error)) {
          throw error;
        }
        return scope.read((token) =>
          readConversationInputTarget(backend.conversations, token, agentId),
        );
      }),
    scope
      .read((token) =>
        readConversationMessages(
          conversationMessageApi(backend.conversations, token),
          { agentId, teamId: initial.teamId, window: { type: "latest" } },
        ),
      )
      .catch((error: unknown) => {
        if (!isRecoverablePageReadFailure(error)) {
          throw error;
        }
        return null;
      }),
  ]);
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
    initialActivityPending: true,
    initialReadErrors: { activity: false, messages: !messages },
  };
}
