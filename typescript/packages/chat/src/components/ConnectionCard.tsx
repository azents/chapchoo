import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import { Badge, Box, Button, Group, Paper, Text, Title } from "@mantine/core";
import { CodexMark } from "./CodexMark";
import classes from "./ConnectionPanel.module.css";
import type { ReactElement, ReactNode } from "react";

export function ConnectionCard(props: {
  basePath?: string;
  selected: boolean;
  name: string;
  codex: string;
  method: string;
  apiKey: boolean;
  badge: string;
  created?: { label: string; text: string; dateTime: string };
  action?: ReactNode;
  choose?: {
    choose: string;
    selected: string;
    onChoose: () => void;
    disabled?: boolean;
  };
}): ReactElement {
  return (
    <Paper
      withBorder
      radius="lg"
      className={classes.card}
      data-selected={props.selected || void 0}
    >
      <Group justify="space-between" wrap="nowrap" align="start">
        <Group gap="sm" wrap="nowrap">
          <CodexMark basePath={props.basePath} />
          <Text size="sm" c="dimmed">
            {props.codex}
            {props.apiKey ? " · API" : ""}
          </Text>
        </Group>
        {props.action}
      </Group>
      <Title order={3} size="lg" mt="lg" className={classes.name}>
        {props.name}
      </Title>
      {props.created && (
        <Text size="xs" c="dimmed" mt="xs">
          {props.created.label}:{" "}
          <time dateTime={props.created.dateTime}>{props.created.text}</time>
        </Text>
      )}
      <Text c="dimmed" size="sm" mt="xs" className={classes.name}>
        {props.method}
      </Text>
      <Badge color={props.apiKey ? "yellow" : "green"} variant="light" mt="md">
        {props.badge}
      </Badge>
      {props.choose && (
        <Box mt="lg">
          <Button
            type="button"
            variant={props.selected ? "filled" : "default"}
            onClick={props.choose.onChoose}
            disabled={props.selected || props.choose.disabled}
            leftSection={
              props.selected ? (
                <NavigationIcon name="check" size="sm" />
              ) : (
                void 0
              )
            }
          >
            {props.selected ? props.choose.selected : props.choose.choose}
          </Button>
        </Box>
      )}
    </Paper>
  );
}
