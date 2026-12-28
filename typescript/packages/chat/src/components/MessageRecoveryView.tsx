"use client";

import { modalGlassBackdrop } from "@chapchoo/ui/ModalGlass";
import { Sheet, SheetViewport } from "@chapchoo/ui/Sheet";
import {
  Button,
  Group,
  Menu,
  Stack,
  Text,
  UnstyledButton,
} from "@mantine/core";
import classes from "./MessageRecovery.module.css";
import { OutgoingIcon } from "./OutgoingIcon";
import type { MessageRecoveryProps } from "../containers/useMessageRecovery";
import type { ReactElement } from "react";

export function MessageRecoveryView({
  copy,
  excerpt,
  retryDisabled,
  mayHaveBeenDelivered,
  deleteDisabled,
  onRetry,
  onDelete,
  sheet,
  opened,
  open,
  close,
}: MessageRecoveryProps): ReactElement {
  const label = (
    <span className={classes.pill}>
      <OutgoingIcon kind="failure" />
      {copy.deliveryFailed}
      <OutgoingIcon kind="expand" />
    </span>
  );
  const actions = [
    {
      kind: "retry",
      label: copy.retryMessage,
      icon: <OutgoingIcon kind="send" />,
      disabled: retryDisabled,
      run: onRetry,
    },
    {
      kind: "delete",
      label: copy.deleteMessage,
      icon: <OutgoingIcon kind="delete" />,
      disabled: deleteDisabled,
      run: onDelete,
      color: "red",
      variant: "light",
    },
  ].filter((action) => !mayHaveBeenDelivered || action.kind === "delete");
  return (
    <Group justify="flex-end" role="alert">
      {sheet ? (
        <>
          <UnstyledButton
            className={classes.target}
            aria-haspopup="dialog"
            aria-expanded={opened}
            onClick={open}
          >
            {label}
          </UnstyledButton>
          <Sheet
            opened={opened}
            onClose={close}
            title={copy.deliveryFailed}
            size="calc(16.5rem + env(safe-area-inset-bottom))"
            closeButtonProps={{ "aria-label": copy.close }}
            overlayProps={modalGlassBackdrop}
          >
            <SheetViewport>
              <Stack className={classes.actions} gap="md">
                {excerpt && (
                  <Text size="sm" c="dimmed" lineClamp={2} dir="auto">
                    {excerpt}
                  </Text>
                )}
                {mayHaveBeenDelivered && (
                  <Text size="sm">{copy.deliveryWarning}</Text>
                )}
                {actions.map((action) => (
                  <Button
                    key={action.label}
                    fullWidth
                    leftSection={action.icon}
                    color={action.color}
                    variant={action.variant}
                    data-destructive={action.color === "red" || undefined}
                    disabled={action.disabled}
                    onClick={() => {
                      close();
                      action.run();
                    }}
                  >
                    {action.label}
                  </Button>
                ))}
              </Stack>
            </SheetViewport>
          </Sheet>
        </>
      ) : (
        <Menu position="bottom-end" returnFocus>
          <Menu.Target>
            <UnstyledButton className={classes.target}>{label}</UnstyledButton>
          </Menu.Target>
          <Menu.Dropdown>
            {actions.map((action) => (
              <Menu.Item
                key={action.label}
                leftSection={action.icon}
                color={action.color}
                disabled={action.disabled}
                onClick={action.run}
              >
                {action.label}
              </Menu.Item>
            ))}
          </Menu.Dropdown>
        </Menu>
      )}
    </Group>
  );
}
