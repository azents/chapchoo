"use client";

import { useEffect, useRef, useState } from "react";
import { chatCopy, requestErrorLabel } from "../copy";
import { modelSelectionCopy } from "../modelSelectionCopy";
import type { ModelSelectionControls } from "../components/ModelSelection";
import type { RequestError } from "../types";

type Saving =
  | { state: "idle" | "saving" }
  | { state: "error"; requestId: string; error: RequestError };

interface ModelTarget {
  conversationId: string;
  launchOperationId: string;
  native: { snapshotId: string; nativeSessionId: string };
}

type Edit = {
  target: ModelTarget;
  expectedRequestId: string | null;
  kind: "model" | "permission";
};

type Speed = 1 | 2 | 3;
type Permission = 1 | 2 | 3;
export type ModelTuning = {
  effort?: string;
  speed?: number;
  permissionMode?: number;
};

type Tuning = { effort?: string; speed?: Speed; permissionMode?: Permission };

interface Choice {
  id: string;
  label: string;
  capabilities?: { efforts: string[]; speeds: number[] };
}

export interface ModelRead {
  target?: Omit<ModelTarget, "native"> & { native?: ModelTarget["native"] };
  current?: Choice;
  savedRequestId?: string;
  savedTuning?: ModelTuning;
  options?: { choices: Choice[]; permissionModes: number[] };
  recovery?: { model?: Choice };
}

interface SaveRequest {
  requestId: string;
  target: ModelTarget;
  modelId?: string;
  tuning: Tuning;
  expectedRequestId?: string;
}

export interface ModelSaveReceipt {
  requestId: string;
  model?: Choice;
  tuning?: ModelTuning;
}

interface ModelSelectionPort<View extends ModelRead> {
  view: View | undefined;
  readFailed: boolean;
  loading: boolean;
  refresh: () => Promise<unknown>;
  update: (change: (previous: View | undefined) => View | undefined) => void;
  save: (request: SaveRequest) => Promise<ModelSaveReceipt>;
  useReceipt: (requestId: string | null) => string | null;
  classify: (error: unknown) => RequestError;
}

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

export function useModelSelection<View extends ModelRead>(
  port: ModelSelectionPort<View>,
  conversationId: string | null,
  unavailable: boolean,
  locale: string,
): ModelSelectionControls {
  const {
    view,
    readFailed,
    loading,
    refresh,
    save: saveModel,
    update,
    useReceipt,
    classify,
  } = port;
  const [edit, setEdit] = useState<Edit | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [tuning, setTuning] = useState<Tuning>({});
  const [saving, setSaving] = useState<Saving>({ state: "idle" });
  const copy = modelSelectionCopy(locale);
  const actionInFlight = useRef(false);
  const receiptId =
    saving.state === "error" && saving.error !== "rejected"
      ? saving.requestId
      : null;
  const savedRequestId = view?.savedRequestId;
  const confirmedRequestId = useReceipt(receiptId);
  useEffect(() => {
    if (
      receiptId &&
      (savedRequestId === receiptId || confirmedRequestId === receiptId)
    ) {
      setEdit(null);
      setSaving({ state: "idle" });
      void refresh();
    }
  }, [confirmedRequestId, receiptId, refresh, savedRequestId]);
  const scoped = view?.target?.conversationId === conversationId ? view : null;
  const scopedTarget = scoped?.target;
  const target = scopedTarget?.native
    ? { ...scopedTarget, native: scopedTarget.native }
    : null;
  const stillCurrent =
    edit !== null &&
    target !== null &&
    matchesEdit(edit, target, scoped?.savedRequestId ?? null);
  const canEdit = target !== null && !readFailed && !unavailable;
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
  const recovery = readFailed || unavailable ? null : scoped?.recovery?.model;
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
    !unavailable && !locked && stillCurrent && !readFailed && changed;

  async function save(): Promise<void> {
    if (actionInFlight.current || !canSave) {
      return;
    }
    const requestId = crypto.randomUUID();
    actionInFlight.current = true;
    setSaving({ state: "saving" });
    try {
      const receipt = await saveModel({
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
      update((previous) => {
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
      setSaving({ state: "error", error: classify(error), requestId });
    }
    try {
      await refresh().catch(() => void 0);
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
    error: readFailed || (edit !== null && !stillCurrent),
    readFailed,
    loading,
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
      void refresh();
    },
  };
}
