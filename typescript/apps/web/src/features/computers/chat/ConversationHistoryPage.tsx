"use client";
import { ConversationHistory } from "@chapchoo/chat/components/ConversationHistory";
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { useConversationHistory } from "./containers/useConversationHistory";

export const ConversationHistoryPage = createReactContainer(
  "ConversationHistoryPage",
  useConversationHistory,
  ConversationHistory,
);
