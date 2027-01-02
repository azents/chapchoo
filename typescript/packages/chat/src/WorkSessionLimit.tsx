"use client";

import { Alert, Button, Group, NumberInput, Stack } from "@mantine/core";
import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { useWorkSessionLimit } from "./containers/useWorkSessionLimit";
import classes from "./WorkSessionView.module.css";

export function WorkSessionLimitView({
  setting,
  value,
  setValue,
  saving,
  failed,
  valid,
  copy,
  save,
}: ReturnType<typeof useWorkSessionLimit>) {
  if (!setting) return null;
  return (
    <details className={classes.tool}>
      <summary>{copy.limit}</summary>
      <Stack gap="xs">
        <NumberInput
          label={copy.limit}
          value={value}
          onChange={setValue}
          min={1}
          max={0xffffffff}
          allowDecimal={false}
          disabled={saving}
        />
        <Group gap="xs">
          <Button
            variant="default"
            disabled={!valid || value === setting.limit || saving}
            onClick={() => {
              if (typeof value === "number") void save(value);
            }}
          >
            {copy.save}
          </Button>
          {!setting.isDefaultLimit && (
            <Button
              variant="subtle"
              disabled={saving}
              onClick={() => void save()}
            >
              {copy.resetLimit}
            </Button>
          )}
        </Group>
        {failed && <Alert role="alert">{copy.saveLimitError}</Alert>}
      </Stack>
    </details>
  );
}

export const WorkSessionLimit = createReactContainer(
  "WorkSessionLimit",
  useWorkSessionLimit,
  WorkSessionLimitView,
);
