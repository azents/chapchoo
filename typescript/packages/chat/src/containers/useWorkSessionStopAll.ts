"use client";

import { useEffect, useRef, useState } from "react";
import type { ConfirmationState } from "@chapchoo/ui/ConfirmationDialog";
import type { WorkSessionClient } from "../agentTaskClient";
import { workSessionCopy } from "../workSessionCopy";

type Availability = "loading" | "available" | "unsupported" | "failed";

interface StopAllControls {
  availability: Availability;
  cancel: string;
  confirmation: ConfirmationState;
  copy: ReturnType<typeof workSessionCopy>;
  opened: boolean;
  onOpen: () => void;
  onCancel: () => void;
  onConfirm: () => void;
  onRetry: () => void;
}

export function useWorkSessionStopAll({
  agentId,
  client,
  locale,
  cancel,
}: {
  agentId: string;
  client: WorkSessionClient;
  locale: string;
  cancel: string;
}): StopAllControls {
  const copy = workSessionCopy(locale);
  const [availability, setAvailability] = useState<Availability>("loading");
  const [attempt, setAttempt] = useState(0);
  const [opened, setOpened] = useState(false);
  const [confirmation, setConfirmation] = useState<ConfirmationState>({
    type: "READY",
  });
  const request = useRef<string | undefined>(undefined);
  useEffect(() => {
    let active = true;
    void client
      .getLimit({ agentId })
      .then((setting) => {
        if (active)
          setAvailability(setting.limit > 0 ? "available" : "unsupported");
      })
      .catch(() => {
        if (active) setAvailability("failed");
      });
    return () => {
      active = false;
    };
  }, [agentId, client, attempt]);

  async function stop() {
    if (confirmation.type === "PENDING") return;
    request.current ??= crypto.randomUUID();
    setConfirmation({ type: "PENDING" });
    try {
      await client.stopAll({ agentId, requestId: request.current });
      request.current = undefined;
      setOpened(false);
      setConfirmation({ type: "READY" });
    } catch {
      setConfirmation({ type: "ERROR", message: copy.stopError });
    }
  }

  return {
    availability,
    cancel,
    confirmation,
    copy,
    opened,
    onOpen: () => setOpened(true),
    onCancel: () => setOpened(false),
    onConfirm: () => void stop(),
    onRetry: () => {
      setAvailability("loading");
      setAttempt((previous) => previous + 1);
    },
  };
}
