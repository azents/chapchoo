"use client";

import { useDisclosure, useMediaQuery } from "@mantine/hooks";
import type { ChatCopy } from "../copy";

interface MessageRecoveryInput {
  copy: ChatCopy;
  excerpt: string;
  retryDisabled: boolean;
  mayHaveBeenDelivered?: boolean;
  deleteDisabled: boolean;
  onRetry: () => void;
  onDelete: () => void;
}

export interface MessageRecoveryProps extends MessageRecoveryInput {
  sheet: boolean;
  opened: boolean;
  open: () => void;
  close: () => void;
}

export function useMessageRecovery(
  input: MessageRecoveryInput,
): MessageRecoveryProps {
  const touch = useMediaQuery(
    "(max-width: 48em), (any-pointer: coarse)",
    false,
  );
  const [opened, { open, close }] = useDisclosure();
  return { ...input, sheet: touch || opened, opened, open, close };
}
