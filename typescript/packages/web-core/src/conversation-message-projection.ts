import { readProjectionBytes } from "./conversation-projection.js";
import type { ConversationChunk } from "./conversation-projection.js";
import type {
  ConversationMessage,
  ConversationMessageRegion,
  ConversationMessageWindow,
} from "./conversation-message-types.js";

export interface MessageScope {
  agentId: string;
  conversationId: string;
}
export type MessageProjection = Omit<ConversationMessage, "text"> & {
  totalBytes: bigint;
  text?: string;
};
export interface MessageProjectionReader {
  current(agentId: string): Promise<string | undefined>;
  messages(
    scope: MessageScope,
    window: ConversationMessageWindow,
  ): Promise<{
    messages: MessageProjection[];
    through: bigint;
  }>;
  message(
    scope: MessageScope,
    messageId: string,
    offset: number,
  ): Promise<ConversationChunk>;
}

const messageReadConcurrency = 5;

export async function readProjectedMessages(
  api: MessageProjectionReader,
  input: {
    agentId: string;
    expectedConversationId?: string | null;
    window: ConversationMessageWindow;
  },
): Promise<ConversationMessageRegion> {
  const conversationId = await api.current(input.agentId);
  const window =
    input.expectedConversationId !== undefined &&
    input.expectedConversationId !== conversationId
      ? { type: "latest" as const }
      : input.window;
  if (!conversationId)
    return {
      agentId: input.agentId,
      messages: [],
      window,
      through: 0n,
      renderedAt: Date.now(),
    };
  const scope = { agentId: input.agentId, conversationId };
  const page = await api.messages(scope, window);
  if (
    page.messages.length > 25 ||
    page.through < 0n ||
    (window.type === "after" &&
      (page.through < window.order ||
        (window.through !== undefined && page.through !== window.through)))
  )
    throw new Error("Conversation message boundary changed");
  const ids = new Set<string>();
  let previous = 0n;
  for (const metadata of page.messages) {
    if (
      !metadata.id ||
      ids.has(metadata.id) ||
      metadata.order <= previous ||
      metadata.order > page.through ||
      metadata.totalBytes < 0n ||
      (window.type === "before" && metadata.order >= window.order) ||
      (window.type === "after" && metadata.order <= window.order)
    )
      throw new Error("Conversation message metadata changed");
    ids.add(metadata.id);
    previous = metadata.order;
  }
  const messages: ConversationMessage[] = [];
  async function read(
    metadata: MessageProjection,
  ): Promise<ConversationMessage> {
    const text =
      metadata.text ??
      new TextDecoder("utf-8", { fatal: true }).decode(
        await readProjectionBytes(
          (offset) => api.message(scope, metadata.id, offset),
          metadata.totalBytes,
        ),
      );
    return {
      id: metadata.id,
      role: metadata.role,
      order: metadata.order,
      receivedAt: metadata.receivedAt,
      text,
      sourceInputId: metadata.sourceInputId,
      sourceInputRequestId: metadata.sourceInputRequestId,
      originalAcceptedAt: metadata.originalAcceptedAt,
      ...(metadata.attachments?.length
        ? { attachments: metadata.attachments }
        : {}),
    };
  }
  for (
    let index = 0;
    index < page.messages.length;
    index += messageReadConcurrency
  ) {
    const batch = page.messages.slice(index, index + messageReadConcurrency);
    messages.push(...(await Promise.all(batch.map(read))));
  }
  const finalConversation = await api.current(input.agentId);
  if (finalConversation !== conversationId)
    throw new Error("Conversation selection changed during message read");
  const first = messages[0]?.order;
  const last = messages.at(-1)?.order;
  return {
    agentId: input.agentId,
    conversationId,
    messages,
    window,
    through: page.through,
    older:
      window.type !== "after" &&
      page.messages.length === 25 &&
      first !== undefined &&
      first > 1n
        ? first
        : undefined,
    next:
      window.type === "after" &&
      page.messages.length === 25 &&
      last !== undefined &&
      last < page.through
        ? { order: last, through: page.through }
        : undefined,
    renderedAt: Date.now(),
  };
}
