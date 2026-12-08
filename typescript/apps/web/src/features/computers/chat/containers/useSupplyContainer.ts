"use client";
import { chatCopy, requestErrorLabel } from "@chapchoo/chat/copy";
import { supplyCopy } from "@chapchoo/chat/supplyCopy";
import { sameHarnessSupply } from "@chapchoo/web-core/conversation-supply";
import { harnessSupplyChoice } from "@chapchoo/web-core/conversation-types";
import { useLocale } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { trpc } from "@/shared/rpc/client";
import { requestError } from "@/shared/rpc/request-error";
import type { RequestError } from "@/shared/rpc/request-error";
import type { SupplyInput, SupplyProps } from "@chapchoo/chat/supplyTypes";
import type { HarnessSupplyChoice } from "@chapchoo/web-core/conversation-types";

type Submission =
  | { type: "ready" | "saved" | "saving" }
  | { type: "error"; requestId: string; error: RequestError };
export function useSupplyContainer({
  agentId,
  active,
  applied,
  unavailable,
  observation,
}: SupplyInput): Omit<SupplyProps, "opened" | "onToggle"> {
  const locale = useLocale();
  const copy = supplyCopy(locale);
  const [draft, setDraft] = useState<HarnessSupplyChoice | null>(null);
  const [submission, setSubmission] = useState<Submission>({ type: "ready" });
  const busy = useRef(false);
  const utils = trpc.useUtils();
  const receiptId =
    submission.type === "error" && submission.error !== "rejected"
      ? submission.requestId
      : null;
  const blocked = receiptId !== null;
  const query = trpc.conversations.supply.useQuery(
    { agentId },
    { enabled: active, retry: false },
  );
  const receipt = trpc.conversations.supplySaveResult.useQuery(
    { agentId, requestId: receiptId ?? "" },
    { enabled: active && blocked, retry: false, refetchInterval: 5_000 },
  );
  const mutation = trpc.conversations.saveSupply.useMutation({ retry: false });
  const saved = query.data;
  const current = draft ?? saved?.choice ?? { type: "managed" };
  const editingLocked = unavailable || submission.type === "saving" || blocked;
  const locked = editingLocked || query.isError || query.isFetching;
  useEffect(() => {
    if (receiptId && receipt.data?.requestId === receiptId) {
      setDraft(null);
      setSubmission({ type: "saved" });
      void utils.conversations.supply.invalidate({ agentId });
    }
  }, [agentId, receipt.data?.requestId, receiptId, utils]);
  async function save(): Promise<void> {
    if (
      busy.current ||
      locked ||
      !saved ||
      !harnessSupplyChoice.safeParse(current).success ||
      sameHarnessSupply(current, saved.choice)
    ) {
      return;
    }
    busy.current = true;
    const requestId = crypto.randomUUID();
    setSubmission({ type: "saving" });
    try {
      try {
        const result = await mutation.mutateAsync({
          agentId,
          requestId,
          expectedRequestId: saved.requestId,
          choice: current,
        });
        if (
          result.requestId !== requestId ||
          !sameHarnessSupply(result.choice, current)
        ) {
          throw new Error("Invalid Codex setup save receipt");
        }
        utils.conversations.supply.setData({ agentId }, (previous) =>
          previous?.requestId === saved.requestId ? result : previous,
        );
        setDraft(null);
        setSubmission({ type: "saved" });
      } catch (error) {
        setSubmission({ type: "error", requestId, error: requestError(error) });
      }
      // A subsequent read failure cannot erase an acknowledged save.
      await utils.conversations.supply
        .invalidate({ agentId })
        .catch(() => void 0);
    } finally {
      busy.current = false;
    }
  }
  return {
    copy,
    observation,
    state: saved
      ? {
          type: "ready",
          saved,
          applied,
          draft: current,
          submission: submission.type === "error" ? "ready" : submission.type,
          saveError:
            submission.type === "error"
              ? requestErrorLabel(chatCopy(locale), submission.error)
              : void 0,
          stale: query.isError,
          writable: !editingLocked,
          saveable:
            !locked &&
            harnessSupplyChoice.safeParse(current).success &&
            !sameHarnessSupply(current, saved.choice),
        }
      : query.isError
        ? { type: "error" }
        : { type: "loading" },
    onMode: (mode) => {
      if (!editingLocked) {
        setDraft(
          mode === "managed"
            ? { type: "managed" }
            : {
                type: "existing",
                path: current.type === "existing" ? current.path : "",
              },
        );
        setSubmission({ type: "ready" });
      }
    },
    onPath: (path) => {
      if (!editingLocked) {
        setDraft({ type: "existing", path });
        setSubmission({ type: "ready" });
      }
    },
    onSave: () => {
      void save();
    },
    onRead: () => {
      void utils.conversations.supply.invalidate({ agentId });
    },
  };
}
