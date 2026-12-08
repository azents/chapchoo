"use client";
import { useChatFocus as useSharedChatFocus } from "@chapchoo/chat/containers/useChatFocus";
import type { AgentsProps } from "../../types";
import type { ChatFocus } from "@chapchoo/chat/types";

export function useChatFocus(
  product: AgentsProps,
  secondaryOverlay = false,
): { product: AgentsProps; focus: ChatFocus } {
  const { focus, captureNestedOpener } = useSharedChatFocus(secondaryOverlay);
  return {
    product: {
      ...product,
      onAction: (value) => {
        captureNestedOpener();
        product.onAction(value);
      },
      onOpenDetails: () => {
        captureNestedOpener();
        product.onOpenDetails();
      },
    },
    focus,
  };
}
