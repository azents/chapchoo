"use client";
import { SystemPrompt } from "@chapchoo/chat/components/SystemPrompt";
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { useSystemPrompt } from "./containers/useSystemPrompt";

export const SystemPromptPage = createReactContainer(
  "SystemPromptPage",
  useSystemPrompt,
  SystemPrompt,
);
