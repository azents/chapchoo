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
import { useDisclosure, useMediaQuery } from "@mantine/hooks";
import classes from "./MessageRecovery.module.css";
import { OutgoingIcon } from "./OutgoingIcon";
import type { ChatCopy } from "../copy";
import type { ReactElement } from "react";

export function MessageRecovery({
  copy,
  excerpt,
  retryDisabled,
  deleteDisabled,
  onRetry,
  onDelete,
}: {
  copy: ChatCopy;
  excerpt: string;
  retryDisabled: boolean;
  deleteDisabled: boolean;
  onRetry: () => void;
  onDelete: () => void;
}): ReactElement {
  const touch = useMediaQuery(
    "(max-width: 48em), (any-pointer: coarse)",
    false,
  );
  const [opened, { open, close }] = useDisclosure();
  const label = (
    <span className={classes.pill}>
      <OutgoingIcon kind="failure" />
      {copy.deliveryFailed}
      <OutgoingIcon kind="expand" />
    </span>
  );
  const actions = [
    {
      label: copy.retryMessage,
      icon: <OutgoingIcon kind="send" />,
      disabled: retryDisabled,
      run: onRetry,
    },
    {
      label: copy.deleteMessage,
      icon: <OutgoingIcon kind="delete" />,
      disabled: deleteDisabled,
      run: onDelete,
      color: "red",
      variant: "light",
    },
  ];
  return (
    <Group justify="flex-end" role="alert">
      {touch || opened ? (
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
