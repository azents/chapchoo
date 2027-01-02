"use client";

import { Button, Stack, Text } from "@mantine/core";
import { ConfirmationDialog } from "@chapchoo/ui/ConfirmationDialog";
import { RetryNotice } from "@chapchoo/ui/Feedback";
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import type { ReactElement } from "react";
import { useWorkSessionStopAll } from "./containers/useWorkSessionStopAll";

export function WorkSessionStopAllView({
  availability,
  cancel,
  confirmation,
  copy,
  opened,
  onOpen,
  onCancel,
  onConfirm,
  onRetry,
}: ReturnType<typeof useWorkSessionStopAll>): ReactElement | null {
  if (availability === "failed") {
    return (
      <Stack gap="xs">
        <Text fw={600}>{copy.stopAll}</Text>
        <RetryNotice
          message={copy.loadError}
          retryLabel={copy.reload}
          onRetry={onRetry}
        />
      </Stack>
    );
  }
  if (availability !== "available") return null;
  return (
    <>
      <Button variant="default" onClick={onOpen}>
        {copy.stopAll}
      </Button>
      <ConfirmationDialog
        opened={opened}
        title={copy.stopAll}
        message={copy.confirmStopAll}
        confirmLabel={copy.stopAll}
        cancelLabel={cancel}
        onConfirm={onConfirm}
        onCancel={onCancel}
        state={confirmation}
        destructive
      />
    </>
  );
}

export const WorkSessionStopAll = createReactContainer(
  "WorkSessionStopAll",
  useWorkSessionStopAll,
  WorkSessionStopAllView,
);
