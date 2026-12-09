import { MessageRole } from "@chapchoo/rpc-client/wire/conversations";
import { readProjectedMessages } from "./conversation-message-projection.js";
import { conversationPieceBytes } from "./conversation-projection.js";
import type * as Wire from "@chapchoo/rpc-client/wire/conversations";
import type {
  ConversationMessageRegion,
  ConversationMessageWindow,
} from "./conversation-message-types.js";

/** Message permission follows the product conversation, not a native source. */
export interface ConversationMessageApi {
  current(
    value: Wire.OwnerConversationRequest,
  ): Promise<Wire.OwnerConversation>;
  messages(value: Wire.OwnerMessagesRequest): Promise<Wire.MessageRegion>;
  readMessage(value: Wire.OwnerMessageRead): Promise<Wire.FieldChunk>;
}
export function readConversationMessages(
  api: ConversationMessageApi,
  input: {
    agentId: string;
    expectedConversationId?: string | null;
    window: ConversationMessageWindow;
  },
): Promise<ConversationMessageRegion> {
  return readProjectedMessages(
    {
      current: async (agentId) =>
        (await api.current({ agentId })).conversation?.conversationId,
      messages: async (scope, window) => {
        const page = await api.messages({
          scope,
          limit: 25,
          before: window.type === "before" ? window.order : undefined,
          after:
            window.type === "after"
              ? { order: window.order, through: window.through }
              : undefined,
        });
        return {
          through: page.through,
          messages: page.messages.map((metadata) => {
            const role =
              metadata.role === MessageRole.MESSAGE_ROLE_USER
                ? "user"
                : metadata.role === MessageRole.MESSAGE_ROLE_AGENT
                  ? "agent"
                  : undefined;
            if (!role) throw new Error("Conversation message role is invalid");
            return { ...metadata, order: metadata.receiptOrder, role };
          }),
        };
      },
      message: (scope, messageId, offset) =>
        api.readMessage({
          scope,
          messageId,
          offset,
          length: conversationPieceBytes,
        }),
    },
    input,
  );
}
