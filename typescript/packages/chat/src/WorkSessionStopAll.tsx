"use client";

import { useEffect, useRef, useState } from "react";
import { Button, Stack, Text } from "@mantine/core";
import {
  ConfirmationDialog,
  type ConfirmationState,
} from "@chapchoo/ui/ConfirmationDialog";
import { RetryNotice } from "@chapchoo/ui/Feedback";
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
  const [availability, setAvailability] = useState<
    "loading" | "available" | "unsupported" | "failed"
  >("loading");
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

  if (availability === "failed") {
    return (
      <Stack gap="xs">
        <Text fw={600}>{copy.stopAll}</Text>
        <RetryNotice
          message={copy.loadError}
          retryLabel={copy.reload}
          onRetry={() => {
            setAvailability("loading");
            setAttempt((previous) => previous + 1);
          }}
        />
      </Stack>
    );
  }
  if (availability !== "available") return null;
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
