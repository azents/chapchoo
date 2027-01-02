"use client";

import { Alert, Button, Group, NumberInput, Stack } from "@mantine/core";
import { useEffect, useState } from "react";
import type { WorkSessionLimitStatus } from "@chapchoo/rpc-client/wire/computers";
import type { WorkSessionClient } from "./agentTaskClient";
import classes from "./WorkSessionView.module.css";
import { workSessionCopy } from "./workSessionCopy";

export function WorkSessionLimit({
  agentId,
  client,
  locale,
}: {
  agentId: string;
  client: WorkSessionClient;
  locale: string;
}) {
  const [setting, setSetting] = useState<WorkSessionLimitStatus>();
  const [value, setValue] = useState<number | string>("");
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const copy = workSessionCopy(locale);

  useEffect(() => {
    let active = true;
    void client
      .getLimit({ agentId })
      .then((current) => {
        if (!active) return;
        setSetting(current);
        setValue(current.limit);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [agentId, client]);

  async function save(limit?: number) {
    setFailed(false);
    setSaving(true);
    try {
      const current = await client.setLimit({ agentId, limit });
      setSetting(current);
      setValue(current.limit);
    } catch {
      setFailed(true);
    } finally {
      setSaving(false);
    }
  }
  if (!setting) return null;
  const valid =
    typeof value === "number" &&
    Number.isInteger(value) &&
    value > 0 &&
    value <= 0xffffffff;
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
