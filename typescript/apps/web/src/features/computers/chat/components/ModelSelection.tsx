"use client";

import { useModelSelection as useSharedModelSelection } from "@chapchoo/chat/containers/useModelSelection";
import { useLocale } from "next-intl";
import { useCallback } from "react";
import { trpc } from "@/shared/rpc/client";
import { requestError } from "@/shared/rpc/request-error";
import type { ModelSelectionControls } from "@chapchoo/chat/components/ModelSelection";

export function useModelSelection(
  agentId: string,
  conversationId: string | null,
  unavailable: boolean,
): ModelSelectionControls {
  const locale = useLocale();
  const utils = trpc.useUtils();
  const query = trpc.conversations.model.useQuery(
    { agentId },
    {
      enabled: !unavailable && Boolean(conversationId),
      retry: false,
      refetchInterval: 5_000,
    },
  );
  const mutation = trpc.conversations.saveModel.useMutation({ retry: false });
  const refresh = useCallback(
    () => utils.conversations.model.invalidate({ agentId }),
    [agentId, utils],
  );

  function useReceipt(requestId: string | null): string | null {
    const result = trpc.conversations.modelSaveResult.useQuery(
      { agentId, requestId: requestId ?? "" },
      {
        enabled: !unavailable && requestId !== null,
        retry: false,
        refetchInterval: 5_000,
      },
    );
    return result.data?.receipt?.requestId ?? null;
  }

  return useSharedModelSelection(
    {
      view: query.data,
      readFailed: query.isError,
      loading: query.isPending && query.isFetching,
      refresh,
      update: (change) =>
        utils.conversations.model.setData({ agentId }, change),
      save: (request) => mutation.mutateAsync({ agentId, ...request }),
      useReceipt,
      classify: requestError,
    },
    conversationId,
    unavailable,
    locale,
  );
}

export type { ModelSelectionControls } from "@chapchoo/chat/components/ModelSelection";
