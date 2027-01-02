"use client";

import { Alert, Stack, Text } from "@mantine/core";
import type { ReactNode } from "react";
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { ConversationQuestion } from "./components/ConversationBody";
import {
  useWorkSessionApproval,
  useWorkSessionApprovals,
} from "./containers/useWorkSessionApprovals";

export function WorkSessionApprovals(
  props: Parameters<typeof useWorkSessionApprovals>[0],
) {
  const { shown, notification, onAccepted } = useWorkSessionApprovals(props);
  if (!shown.length) return null;
  return (
    <WorkSessionApprovalsView>
      {shown.map((request) => (
        <WorkSessionApproval
          key={request.generation + ":" + request.responder}
          request={request}
          client={props.client}
          locale={props.locale}
          focus={
            request.notificationId === notification?.id
              ? notification
              : undefined
          }
          onAccepted={() => onAccepted(request)}
        />
      ))}
    </WorkSessionApprovalsView>
  );
}

export function WorkSessionApprovalsView({
  children,
}: {
  children: ReactNode;
}) {
  return <Stack gap="sm">{children}</Stack>;
}

export function WorkSessionApprovalView({
  appearance,
  title,
  record,
  copy,
  writable,
  controls,
  error,
}: ReturnType<typeof useWorkSessionApproval>) {
  return (
    <Stack gap={4} ref={appearance} tabIndex={-1} aria-label={title}>
      <Text size="sm" fw={600}>
        {title}
      </Text>
      <ConversationQuestion
        record={record}
        copy={copy}
        writable={writable}
        controls={controls}
      />
      {error && <Alert role="alert">{copy.invalid}</Alert>}
    </Stack>
  );
}

const WorkSessionApproval = createReactContainer(
  "WorkSessionApproval",
  useWorkSessionApproval,
  WorkSessionApprovalView,
);
