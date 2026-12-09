import { MessageRole } from "@chapchoo/rpc-client/wire/conversations";
import { projectMessagePage } from "./conversation-message-projection.js";
import { conversationPieceBytes } from "./conversation-projection.js";
import type * as Wire from "@chapchoo/rpc-client/wire/conversations";
import type { MessageProjection } from "./conversation-message-projection.js";
import type {
  ConversationMessageRegion,
  ConversationMessageWindow,
} from "./conversation-message-types.js";

/** Message permission follows the product conversation, not a native source. */
export interface ConversationMessageApi {
  readMessagePage(
    value: Wire.OwnerMessagesRequest,
    receive: (frame: Wire.MessagePageFrame) => void,
  ): Promise<void>;
}

async function completeMessagePage(
  api: ConversationMessageApi,
  request: Wire.OwnerMessagesRequest,
): Promise<{ page: Wire.MessageRegion; texts: string[] }> {
  let page: Wire.MessageRegion | undefined;
  let offset = 0;
  const texts: string[] = [];
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const sections: string[] = [];
  const skipEmptyBodies = () => {
    while (page?.messages[texts.length]?.totalBytes === 0n) texts.push("");
  };
  await api.readMessagePage(request, (frame) => {
    if (
      frame.region &&
      !frame.body &&
      !page &&
      frame.region.messages.length <= request.limit
    ) {
      page = frame.region;
      skipEmptyBodies();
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
      skipEmptyBodies();
    }
  });
  if (!page || page.messages.length !== texts.length) {
    throw new Error("Conversation message page is incomplete");
  }
  return { page, texts };
}
export async function readConversationMessages(
  api: ConversationMessageApi,
  input: {
    agentId: string;
    teamId?: string;
    expectedConversationId?: string | null;
    window: ConversationMessageWindow;
  },
): Promise<ConversationMessageRegion> {
  const { agentId, expectedConversationId, window } = input;
  const { page, texts } = await completeMessagePage(api, {
    scope: { agentId, conversationId: "" },
    expectedConversationId: expectedConversationId ?? undefined,
    limit: 25,
    before: window.type === "before" ? window.order : undefined,
    after:
      window.type === "after"
        ? { order: window.order, through: window.through }
        : undefined,
    teamId: input.teamId,
    cachedHead: undefined,
  });
  if (
    !page.reset &&
    page.conversationId &&
    page.conversationId !== expectedConversationId
  ) {
    throw new Error("Conversation selection changed during message read");
  }
  return projectMessagePage(
    agentId,
    page.conversationId,
    page.reset ? { type: "latest" } : window,
    {
      through: page.through,
      messages: page.messages.map(
        ({ receiptOrder, ...metadata }, index): MessageProjection => {
          const role =
            metadata.role === MessageRole.MESSAGE_ROLE_USER
              ? "user"
              : metadata.role === MessageRole.MESSAGE_ROLE_AGENT
                ? "agent"
                : undefined;
          const text = texts[index];
          if (!role || text === undefined)
            throw new Error("Conversation message is invalid");
          return { ...metadata, order: receiptOrder, role, text };
        },
      ),
    },
  );
}
