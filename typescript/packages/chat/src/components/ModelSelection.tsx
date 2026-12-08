"use client";

import { SingleChoiceRows } from "@chapchoo/ui/SingleChoiceRows";
import { Alert, Button, Group, Stack, Text } from "@mantine/core";
import type { modelSelectionCopy } from "../modelSelectionCopy";
import type { RequestError } from "../types";
import type { ReactElement, Ref } from "react";

type Choice = { id: string; label: string };

export interface ModelSelectionControls {
  copy: ReturnType<typeof modelSelectionCopy>;
  editing: boolean;
  editKind?: "model" | "permission";
  canEdit: boolean;
  draft: string | null;
  choices?: Choice[];
  current?: Choice;
  recovery?: Choice | null;
  busy: boolean;
  locked: boolean;
  saving:
    | { state: "idle" | "saving" }
    | { state: "error"; requestId: string; error: RequestError };
  leave: () => void;
  saveError?: string;
  error: boolean;
  readFailed: boolean;
  loading: boolean;
  canSave: boolean;
  tuning: { effort?: string; speed?: number; permissionMode?: number };
  effortChoices: Choice[];
  speedChoices: Choice[];
  permissionChoices: Choice[];
  permissionLabel?: string;
  permissionValue?: number;
  canEditPermission: boolean;
  editPermission: () => void;
  choosePermission: (value: string) => void;
  edit: () => void;
  recover: () => void;
  choose: (id: string) => void;
  chooseEffort: (value: string) => void;
  chooseSpeed: (value: string) => void;
  save: () => void;
  refresh: () => void;
}

export function ModelSelectionEntry({
  controls,
  buttonRef,
  kind = "model",
}: {
  controls: ModelSelectionControls;
  buttonRef?: Ref<HTMLButtonElement>;
  kind?: "model" | "permission";
}): ReactElement {
  const { copy } = controls;
  const permission = kind === "permission";
  const value = permission ? controls.permissionLabel : controls.current?.label;
  return (
    <>
      <Button
        variant="default"
        fullWidth
        ref={buttonRef}
        onClick={permission ? controls.editPermission : controls.edit}
        disabled={permission ? !controls.canEditPermission : !controls.canEdit}
        justify="space-between"
        rightSection={
          value ? (
            <Text size="sm" c="dimmed">
              {value}
            </Text>
          ) : (
            void 0
          )
        }
      >
        {permission ? copy.permission : copy.model}
      </Button>
      {controls.readFailed ? (
        <Group gap="xs" role="alert">
          <Text size="sm" c="red">
            {permission ? copy.permissionReadError : copy.unavailable}
          </Text>
          {!permission ? (
            <Button size="xs" variant="subtle" onClick={controls.refresh}>
              {copy.refresh}
            </Button>
          ) : null}
        </Group>
      ) : null}
    </>
  );
}

export function ModelSelectionPage({
  controls,
  actionRef,
}: {
  controls: ModelSelectionControls;
  actionRef?: Ref<HTMLButtonElement>;
}): ReactElement {
  const { copy } = controls;
  const permission = controls.editKind === "permission";
  return (
    <Stack gap="sm">
      <Text size="sm" c="dimmed">
        {copy.apply}
      </Text>
      {controls.loading ? (
        <Text aria-busy="true" size="sm">
          …
        </Text>
      ) : controls.error || !controls.choices ? (
        <Group justify="space-between">
          <Text size="sm" role="alert">
            {permission ? copy.permissionReadError : copy.unavailable}
          </Text>
          <Button size="xs" variant="subtle" onClick={controls.refresh}>
            {copy.refresh}
          </Button>
        </Group>
      ) : permission ? (
        <SingleChoiceRows
          label={copy.permission}
          choices={controls.permissionChoices}
          value={controls.permissionValue?.toString() ?? null}
          disabled={controls.locked}
          onChange={controls.choosePermission}
        />
      ) : controls.choices.length === 0 ? (
        <Text size="sm">{copy.empty}</Text>
      ) : (
        <SingleChoiceRows
          label={copy.change}
          choices={controls.choices}
          value={controls.draft}
          disabled={controls.locked}
          onChange={controls.choose}
        />
      )}
      {!permission && controls.effortChoices.length > 0 ? (
        <SingleChoiceRows
          label={copy.effort}
          choices={controls.effortChoices}
          value={controls.tuning.effort ?? ""}
          disabled={controls.locked}
          onChange={controls.chooseEffort}
        />
      ) : null}
      {!permission && controls.speedChoices.length > 0 ? (
        <SingleChoiceRows
          label={copy.speed}
          choices={controls.speedChoices}
          value={controls.tuning.speed?.toString() ?? ""}
          disabled={controls.locked}
          onChange={controls.chooseSpeed}
        />
      ) : null}
      {controls.saveError ? (
        <Alert color="red">{controls.saveError}</Alert>
      ) : null}
      <Group justify="flex-end">
        <Button
          variant="default"
          ref={controls.locked ? null : actionRef}
          data-autofocus={!controls.locked || void 0}
          onClick={controls.leave}
          disabled={controls.locked}
        >
          {copy.cancel}
        </Button>
        <Button
          loading={controls.busy}
          onClick={controls.save}
          disabled={!controls.canSave}
        >
          {copy.save}
        </Button>
      </Group>
    </Stack>
  );
}
