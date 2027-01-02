"use client";

import { useEffect, useRef, useState } from "react";
import { Button } from "@mantine/core";
import {
  ConfirmationDialog,
  type ConfirmationState,
} from "@chapchoo/ui/ConfirmationDialog";
import type { WorkSessionClient } from "./agentTaskClient";
import { workSessionCopy } from "./workSessionCopy";

export function WorkSessionStopAll({
  agentId,
  client,
  locale,
  cancel,
}: {
  agentId: string;
  client: WorkSessionClient;
  locale: string;
  cancel: string;
}) {
  const copy = workSessionCopy(locale);
  const [supported, setSupported] = useState(false);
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
        if (active) setSupported(setting.limit > 0);
      })
      .catch(() => {
        if (active) setSupported(false);
      });
    return () => {
      active = false;
    };
  }, [agentId, client]);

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

  if (!supported) return null;
  return (
    <>
      <Button variant="default" onClick={() => setOpened(true)}>
        {copy.stopAll}
      </Button>
      <ConfirmationDialog
        opened={opened}
        title={copy.stopAll}
        message={copy.confirmStopAll}
        confirmLabel={copy.stopAll}
        cancelLabel={cancel}
        onConfirm={() => void stop()}
        onCancel={() => setOpened(false)}
        state={confirmation}
        destructive
      />
    </>
  );
}
