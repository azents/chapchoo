import { MessageRole } from "@chapchoo/rpc-client/wire/conversations";
import { readProjectedMessages } from "./conversation-message-projection.js";
import { conversationPieceBytes } from "./conversation-projection.js";
import type * as Wire from "@chapchoo/rpc-client/wire/conversations";
import type { MessageProjection } from "./conversation-message-projection.js";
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
  readMessagePage?(
    value: Wire.OwnerMessagesRequest,
    receive: (frame: Wire.MessagePageFrame) => void,
  ): Promise<boolean>;
}

async function completeMessagePage(
  api: ConversationMessageApi,
  request: Wire.OwnerMessagesRequest,
): Promise<{ page: Wire.MessageRegion; texts?: string[] }> {
  let page: Wire.MessageRegion | undefined;
  let offset = 0;
  const texts: string[] = [];
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const sections: string[] = [];
  const supported = await api.readMessagePage?.(request, (frame) => {
    if (
      frame.region &&
      !frame.body &&
      !page &&
      frame.region.messages.length <= request.limit
    ) {
      page = frame.region;
      return;
    }
    const message = page?.messages[texts.length];
    const chunk = frame.body;
    if (
      !message ||
      !chunk ||
      frame.region ||
      chunk.offset !== offset ||
      chunk.totalBytes !== message.totalBytes ||
      !chunk.content.length ||
      chunk.content.length > conversationPieceBytes ||
      BigInt(offset + chunk.content.length) > message.totalBytes
    ) {
      throw new Error("Conversation message page is invalid");
    }
    offset += chunk.content.length;
    const complete = BigInt(offset) === message.totalBytes;
    sections.push(decoder.decode(chunk.content, { stream: !complete }));
    if (complete) {
      texts.push(sections.join(""));
      sections.length = 0;
      offset = 0;
    }
  });
  if (!supported) return { page: await api.messages(request) };
  if (!page || page.messages.length !== texts.length) {
    throw new Error("Conversation message page is incomplete");
  }
  return { page, texts };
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
        const { page, texts } = await completeMessagePage(api, {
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
          messages: page.messages.map((metadata, index): MessageProjection => {
            const role =
              metadata.role === MessageRole.MESSAGE_ROLE_USER
                ? "user"
                : metadata.role === MessageRole.MESSAGE_ROLE_AGENT
                  ? "agent"
                  : undefined;
            if (!role) throw new Error("Conversation message role is invalid");
            return {
              ...metadata,
              order: metadata.receiptOrder,
              role,
              text: texts?.[index],
            };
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
