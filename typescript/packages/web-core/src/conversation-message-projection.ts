import type {
  ConversationMessage,
  ConversationMessageRegion,
  ConversationMessageWindow,
} from "./conversation-message-types.js";

export interface MessageScope {
  agentId: string;
  conversationId: string;
}
export type MessageProjection = ConversationMessage & { totalBytes: bigint };
export function projectMessagePage(
  agentId: string,
  conversationId: string | undefined,
  window: ConversationMessageWindow,
  page: { messages: MessageProjection[]; through: bigint },
): ConversationMessageRegion {
  if (!conversationId && (page.messages.length !== 0 || page.through !== 0n)) {
    throw new Error("Conversation is missing from its message page");
  }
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
  const messages: ConversationMessage[] = page.messages.map((message) => ({
    id: message.id,
    role: message.role,
    order: message.order,
    receivedAt: message.receivedAt,
    text: message.text,
    ...(message.voiceCaption ? { voiceCaption: true } : {}),
    sourceInputId: message.sourceInputId,
    sourceInputRequestId: message.sourceInputRequestId,
    originalAcceptedAt: message.originalAcceptedAt,
    ...(message.attachments?.length
      ? { attachments: message.attachments }
      : {}),
  }));
  const first = messages[0]?.order;
  const last = messages.at(-1)?.order;
  return {
    agentId,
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
