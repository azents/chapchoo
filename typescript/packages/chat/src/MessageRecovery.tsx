"use client";

import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { MessageRecoveryView } from "./components/MessageRecoveryView";
import { useMessageRecovery } from "./containers/useMessageRecovery";

export const MessageRecovery = createReactContainer(
  "MessageRecovery",
  useMessageRecovery,
  MessageRecoveryView,
);
