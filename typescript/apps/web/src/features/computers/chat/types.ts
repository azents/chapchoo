import type { AgentsInput, AgentsProps } from "../types";
import type { ChatProps as SharedChatProps } from "@chapchoo/chat/types";
import type { AppNavigation } from "@chapchoo/ui/AppNavigation";
import type { AgentView } from "@chapchoo/web-core/computer";
import type { ConversationMessageRegion } from "@chapchoo/web-core/conversation-message-types";
import type { ConversationRegion } from "@chapchoo/web-core/conversation-types";
import type { ReactNode } from "react";

export type {
  AnswerRequestError,
  ChatFileError,
  ChatSettingsPage,
  ChatSettingsPages,
  ConversationControls,
  MessageControls,
  RetainedInputAction,
} from "@chapchoo/chat/types";

export type ChatInput = AgentsInput & {
  initialConversation: ConversationRegion;
  initialMessages: ConversationMessageRegion;
  initialActivityPending?: boolean;
  initialReadErrors?: { activity: boolean; messages: boolean };
};

export interface ChatProps extends Omit<
  SharedChatProps,
  "agent" | "locale" | "basePath" | "detailLink"
> {
  product: AgentsProps;
  agent: AgentView;
  navigation: AppNavigation | null;
  accountControls: ReactNode;
  secondaryOverlay: boolean;
  agentNavigation: ReactNode;
  navOpened: boolean;
  desktopNavCollapsed: boolean;
  onToggleDesktopNav: () => void;
  onOpenNav: () => void;
  onOpenAgentDetails?: SharedChatProps["detailLink"]["onClick"];
  onCloseNav: () => void;
}
