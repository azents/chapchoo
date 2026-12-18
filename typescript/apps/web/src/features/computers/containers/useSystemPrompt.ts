"use client";
import { useSystemPromptEditor } from "@chapchoo/chat/containers/useSystemPromptEditor";
import { systemPromptCopy } from "@chapchoo/chat/systemPromptCopy";
import { useAuth } from "@chapchoo/web-core/auth-context";
import { useMediaQuery } from "@mantine/hooks";
import { useLocale } from "next-intl";
import { trpc } from "@/shared/rpc/client";
import type { SystemPromptProps } from "@chapchoo/chat/systemPromptTypes";

interface SystemPromptInput {
  agentId: string;
  unavailable: boolean;
}

export function useSystemPrompt(input: SystemPromptInput): SystemPromptProps {
  const auth = useAuth();
  const copy = systemPromptCopy(useLocale());
  const mobile = useMediaQuery("(max-width: 48em)");
  const utils = trpc.useUtils();
  const mutation = trpc.computers.saveSystemPrompt.useMutation({
    retry: false,
  });
  const { agentId } = input;
  return useSystemPromptEditor({
    agentId,
    copy,
    mobile,
    unavailable: input.unavailable || auth.state.type !== "AUTHENTICATED",
    async read() {
      return (await utils.computers.systemPrompt.fetch({ agentId })).content;
    },
    async write(content) {
      await mutation.mutateAsync({ agentId, content });
      void utils.computers.systemPrompt.invalidate({ agentId });
    },
  });
}
