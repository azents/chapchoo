"use client";

import { SingleChoiceRows } from "@chapchoo/ui/SingleChoiceRows";
import { Alert, Button, Group, Stack, Text } from "@mantine/core";
import { useLocale } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { trpc } from "@/shared/rpc/client";
import { requestError } from "@/shared/rpc/request-error";
import { chatCopy, requestErrorLabel } from "../copy";
import { modelSelectionCopy } from "../modelSelectionCopy";
import type { RequestError } from "@/shared/rpc/request-error";
import type { ReactElement, Ref } from "react";

type Saving =
  | { state: "idle" | "saving" }
  | { state: "error"; requestId: string; error: RequestError };

type ModelTarget = {
  conversationId: string;
  launchOperationId: string;
  native: { snapshotId: string; nativeSessionId: string };
};

type Edit = {
  target: ModelTarget;
  expectedRequestId: string | null;
  kind: "model" | "permission";
};

type Speed = 1 | 2 | 3;
type Permission = 1 | 2 | 3;
type Tuning = { effort?: string; speed?: Speed; permissionMode?: Permission };

const permissionOrder = [1, 2, 3] as const;

function supportedPermission(value?: number): Permission | null {
  return permissionOrder.find((mode) => mode === value) ?? null;
}

function supportedSpeed(value?: number): Speed | null {
  return value === 1 || value === 2 || value === 3 ? value : null;
}

function effortName(value: string): string {
  if (value === "xhigh") {
    return "Extra high";
  }
  return value.charAt(0).toUpperCase() + value.slice(1);
}

function matchesEdit(
  edit: Edit,
  target: ModelTarget,
  prior: string | null,
): boolean {
  return (
    target.conversationId === edit.target.conversationId &&
    target.launchOperationId === edit.target.launchOperationId &&
    target.native.snapshotId === edit.target.native.snapshotId &&
    target.native.nativeSessionId === edit.target.native.nativeSessionId &&
    prior === edit.expectedRequestId
  );
}

export function useModelSelection(
  agentId: string,
  conversationId: string | null,
  unavailable: boolean,
) {
  const [edit, setEdit] = useState<Edit | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [tuning, setTuning] = useState<Tuning>({});
  const [saving, setSaving] = useState<Saving>({ state: "idle" });
  const locale = useLocale();
  const copy = modelSelectionCopy(locale);
  const actionInFlight = useRef(false);
  const utils = trpc.useUtils();
  const query = trpc.conversations.model.useQuery(
    { agentId },
    {
      enabled: !unavailable && Boolean(conversationId),
      retry: false,
      refetchInterval: 5_000,
    },
  );
  const mutation = trpc.conversations.saveModel.useMutation({ retry: false });
  const receiptId =
    saving.state === "error" && saving.error !== "rejected"
      ? saving.requestId
      : null;
  const result = trpc.conversations.modelSaveResult.useQuery(
    { agentId, requestId: receiptId ?? "" },
    {
      enabled: !unavailable && receiptId !== null,
      retry: false,
      refetchInterval: 5_000,
    },
  );
  const savedRequestId = query.data?.savedRequestId;
  const confirmedRequestId = result.data?.receipt?.requestId;
  useEffect(() => {
    if (
      receiptId &&
      (savedRequestId === receiptId || confirmedRequestId === receiptId)
    ) {
      setEdit(null);
      setSaving({ state: "idle" });
      void utils.conversations.model.invalidate({ agentId });
    }
  }, [agentId, confirmedRequestId, receiptId, savedRequestId, utils]);
  const scoped =
    query.data?.target?.conversationId === conversationId ? query.data : null;
  const scopedTarget = scoped?.target;
  const target = scopedTarget?.native
    ? { ...scopedTarget, native: scopedTarget.native }
    : null;
  const stillCurrent =
    edit !== null &&
    target !== null &&
    matchesEdit(edit, target, scoped?.savedRequestId ?? null);
  const canEdit = target !== null && !query.isError && !unavailable;
  const choices = stillCurrent ? scoped?.options?.choices : void 0;
  const current = scoped?.current;
  const saved = scoped?.savedTuning;
  const permissionModes = permissionOrder.filter((mode) =>
    scoped?.options?.permissionModes.includes(mode),
  );
  const permissionLabels = {
    1: copy.approveForMe,
    2: copy.fullAccess,
    3: copy.askForApproval,
  };
  const savedPermission = supportedPermission(saved?.permissionMode) ?? void 0;
  const permissionChoices = permissionModes.map((mode) => ({
    id: String(mode),
    label: permissionLabels[mode],
  }));
  const candidate = choices?.find((choice) => choice.id === draft);
  const capabilities = candidate?.capabilities;
  const speeds = capabilities?.speeds.flatMap((value) => {
    const speed = supportedSpeed(value);
    return speed === null ? [] : [speed];
  });
  const effortChoices = capabilities?.efforts.length
    ? [
        { id: "", label: copy.inherit },
        ...capabilities.efforts.map((id) => ({ id, label: effortName(id) })),
      ]
    : [];
  const speedChoices = speeds?.length
    ? [
        { id: "", label: copy.inherit },
        ...speeds.map((speed) => ({
          id: String(speed),
          label:
            speed === 1
              ? copy.standard
              : speed === 2
                ? copy.fast
                : copy.ultrafast,
        })),
      ]
    : [];
  const recovery =
    query.isError || unavailable ? null : scoped?.recovery?.model;
  const busy = saving.state === "saving";
  const locked = busy || receiptId !== null;
  const permissionEdit = edit?.kind === "permission";
  const chosenPermission = tuning.permissionMode;
  const changed = permissionEdit
    ? chosenPermission !== void 0 &&
      permissionModes.includes(chosenPermission) &&
      chosenPermission !== savedPermission
    : candidate !== void 0 &&
      (tuning.effort === void 0 ||
        capabilities?.efforts.includes(tuning.effort) === true) &&
      (tuning.speed === void 0 || speeds?.includes(tuning.speed) === true) &&
      (draft !== current?.id ||
        tuning.effort !== saved?.effort ||
        tuning.speed !== saved?.speed);
  const canSave =
    !unavailable && !locked && stillCurrent && !query.isError && changed;

  async function save(): Promise<void> {
    if (actionInFlight.current || !canSave) {
      return;
    }
    const requestId = crypto.randomUUID();
    actionInFlight.current = true;
    setSaving({ state: "saving" });
    try {
      const receipt = await mutation.mutateAsync({
        agentId,
        requestId,
        target: edit.target,
        ...(!permissionEdit && candidate ? { modelId: candidate.id } : {}),
        tuning: permissionEdit
          ? { permissionMode: chosenPermission }
          : { effort: tuning.effort, speed: tuning.speed },
        expectedRequestId: edit.expectedRequestId ?? void 0,
      });
      if (
        receipt.requestId !== requestId ||
        (permissionEdit
          ? receipt.tuning?.permissionMode !== chosenPermission
          : receipt.model?.id !== candidate?.id)
      ) {
        throw new Error("Invalid model settings save receipt");
      }
      // The receipt is historical if the scope or accepted save has changed.
      utils.conversations.model.setData({ agentId }, (previous) => {
        const cached = previous?.target;
        return previous &&
          cached?.native &&
          matchesEdit(
            edit,
            { ...cached, native: cached.native },
            previous.savedRequestId ?? null,
          )
          ? {
              ...previous,
              current: permissionEdit ? previous.current : receipt.model,
              savedTuning: permissionEdit
                ? {
                    ...previous.savedTuning,
                    permissionMode: receipt.tuning?.permissionMode,
                  }
                : {
                    ...receipt.tuning,
                    permissionMode: previous.savedTuning?.permissionMode,
                  },
              savedRequestId: receipt.requestId,
              recovery: permissionEdit ? previous.recovery : void 0,
            }
          : previous;
      });
      setEdit(null);
      setSaving({ state: "idle" });
    } catch (error) {
      setSaving({ state: "error", error: requestError(error), requestId });
    }
    try {
      await utils.conversations.model
        .invalidate({ agentId })
        .catch(() => void 0);
    } finally {
      actionInFlight.current = false;
    }
  }

  function leave(): void {
    if (!locked && !actionInFlight.current) {
      setEdit(null);
      setDraft(null);
      setTuning({});
      setSaving({ state: "idle" });
    }
  }

  function enter(useCurrent: boolean, kind: Edit["kind"] = "model"): void {
    if (locked || !canEdit) {
      return;
    }
    setDraft(useCurrent ? (current?.id ?? null) : null);
    setTuning(
      useCurrent
        ? {
            effort: saved?.effort,
            speed: supportedSpeed(saved?.speed) ?? void 0,
            permissionMode: savedPermission,
          }
        : { permissionMode: savedPermission },
    );
    setEdit({
      target,
      expectedRequestId: scoped?.savedRequestId ?? null,
      kind,
    });
  }

  return {
    copy,
    editing: edit !== null,
    editKind: edit?.kind,
    canEdit,
    draft,
    choices,
    current,
    recovery,
    busy,
    locked,
    saving,
    leave,
    saveError:
      saving.state === "error"
        ? requestErrorLabel(chatCopy(locale), saving.error)
        : void 0,
    error: query.isError || (edit !== null && !stillCurrent),
    readFailed: query.isError,
    loading: query.isPending && query.isFetching,
    canSave,
    tuning,
    effortChoices,
    speedChoices,
    permissionChoices,
    permissionLabel: savedPermission
      ? permissionLabels[savedPermission]
      : void 0,
    permissionValue: tuning.permissionMode,
    canEditPermission: canEdit && permissionModes.length > 0,
    editPermission: () => enter(true, "permission"),
    choosePermission: (value: string): void => {
      setTuning((previous) => ({
        ...previous,
        permissionMode: supportedPermission(Number(value)) ?? void 0,
      }));
    },
    edit: () => enter(true),
    recover: () => enter(false),
    choose: (id: string): void => {
      if (id !== draft) {
        setDraft(id);
        setTuning({});
      }
    },
    chooseEffort: (value: string): void => {
      setTuning((previous) => ({ ...previous, effort: value || void 0 }));
    },
    chooseSpeed: (value: string): void => {
      setTuning((previous) => ({
        ...previous,
        speed: supportedSpeed(Number(value)) ?? void 0,
      }));
    },
    save: () => {
      void save();
    },
    refresh: () => {
      void utils.conversations.model.invalidate({ agentId });
    },
  };
}

export type ModelSelectionControls = ReturnType<typeof useModelSelection>;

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
    <Stack gap="xs">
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
    </Stack>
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
