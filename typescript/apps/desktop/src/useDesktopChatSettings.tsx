import { affects, useChanges } from "@chapchoo/chat/changes";
import {
  InstructionEvidenceContent,
  InstructionEvidenceNotice,
} from "@chapchoo/chat/components/InstructionEvidence";
import { SupplyContent } from "@chapchoo/chat/components/Supply";
import { useModelSelection } from "@chapchoo/chat/containers/useModelSelection";
import { chatCopy } from "@chapchoo/chat/copy";
import { instructionEvidenceCopy } from "@chapchoo/chat/instructionEvidenceCopy";
import { supplyCopy } from "@chapchoo/chat/supplyCopy";
import { useCallback, useEffect, useRef, useState } from "react";
import { desktop, desktopError } from "./desktop";
import { chatRequestError } from "./chatRequestError";
import type { ModelSelectionControls } from "@chapchoo/chat/components/ModelSelection";
import type {
  ModelRead,
  ModelSaveReceipt,
} from "@chapchoo/chat/containers/useModelSelection";
import type {
  SupplyChoice,
  SupplyState,
  SupplyProps,
} from "@chapchoo/chat/supplyTypes";
import type { ChatSettingsPage, ChatSettingsPages } from "@chapchoo/chat/types";
import type {
  ConversationHeader,
  HarnessSupplyChoice,
  SavedHarnessSupply,
} from "@chapchoo/web-core/conversation-types";
import type { CodexSource } from "./desktop";
import { sameHarnessSupply } from "@chapchoo/web-core/conversation-supply";
import { harnessSupplyChoice } from "@chapchoo/web-core/conversation-types";
import { requestErrorLabel } from "@chapchoo/chat/copy";
import type {
  ChatOperations,
  ModelReceipt as NativeReceipt,
  NativeModel,
  RemoteSupplyOperations,
} from "./desktopChat";

type Read<T> =
  { state: "loading" | "error"; value?: T } | { state: "ready"; value: T };

function useScopedRead<T>(
  key: string | null,
  read: () => Promise<T>,
  interval?: number,
  agentId?: string,
): {
  result: Read<T>;
  refresh: () => Promise<void>;
  update: (change: (previous: T | undefined) => T | undefined) => void;
} {
  const changes = useChanges();
  const [data, setData] = useState<{ key: string; result: Read<T> }>();
  const [attempt, setAttempt] = useState(0);
  const refresh = useCallback((): Promise<void> => {
    setAttempt((value) => value + 1);
    return Promise.resolve();
  }, []);
  useEffect(() => {
    if (key === null) return;
    let active = true;
    let timer: number | undefined;
    let reading = false;
    let queued = false;
    async function fetch(scope: string): Promise<void> {
      if (reading) {
        queued = true;
        return;
      }
      reading = true;
      try {
        const value = await read();
        if (active) setData({ key: scope, result: { state: "ready", value } });
      } catch {
        if (active) setData({ key: scope, result: { state: "error" } });
      }
      reading = false;
      if (active && queued) {
        queued = false;
        void fetch(scope);
      } else if (active && interval && !(changes && agentId))
        timer = window.setTimeout(() => void fetch(scope), interval);
    }
    const unsubscribe = agentId
      ? changes?.observe((change) => {
          if (affects(change, agentId)) void fetch(key);
        })
      : undefined;
    void fetch(key);
    return (): void => {
      active = false;
      unsubscribe?.();
      window.clearTimeout(timer);
    };
  }, [attempt, interval, key, read, changes, agentId]);

  return {
    result: data?.key === key ? data.result : { state: "loading" },
    refresh,
    update: (change) =>
      setData((previous) => {
        if (!key || previous?.key !== key) return previous;
        const value = change(previous.result.value);
        return value === undefined
          ? undefined
          : { key, result: { state: "ready", value } };
      }),
  };
}

const speeds = { standard: 1, fast: 2, ultrafast: 3 } as const;
const permissions = {
  approve_for_me: 1,
  full_access: 2,
  ask_for_approval: 3,
} as const;
const speedValues = { 1: "standard", 2: "fast", 3: "ultrafast" } as const;
const permissionValues = {
  1: "approve_for_me",
  2: "full_access",
  3: "ask_for_approval",
} as const;

function modelChoice(
  choice: NonNullable<NativeModel["model"]>,
): NonNullable<ModelRead["current"]> {
  return {
    ...choice,
    capabilities: choice.capabilities
      ? {
          efforts: choice.capabilities.efforts,
          speeds: choice.capabilities.speeds.map((speed) => speeds[speed]),
        }
      : undefined,
  };
}

function modelTuning(
  value: NativeModel["tuning"],
): NonNullable<ModelRead["savedTuning"]> {
  return {
    effort: value.effort,
    speed: value.speed ? speeds[value.speed] : undefined,
    permissionMode: value.permission_mode
      ? permissions[value.permission_mode]
      : undefined,
  };
}

function modelReceipt(receipt: NativeReceipt): ModelSaveReceipt {
  return {
    requestId: receipt.requestId,
    model: receipt.model ? modelChoice(receipt.model) : undefined,
    tuning: modelTuning(receipt.tuning),
  };
}

function useNativeModel(
  operations: ChatOperations,
  agentId: string,
  header: ConversationHeader,
  locale: string,
): ModelSelectionControls {
  const { conversationId, native } = header;
  const key = conversationId
    ? JSON.stringify([agentId, conversationId, native])
    : null;
  const read = useCallback(async (): Promise<ModelRead> => {
    const model = await operations.model(agentId);
    if (
      !model ||
      model.target.conversationId !== conversationId ||
      model.target.native.snapshotId !== native?.snapshotId ||
      model.target.native.nativeSessionId !== native.nativeSessionId
    )
      return {};
    const current = model.model ? modelChoice(model.model) : undefined;
    return {
      target: model.target,
      current,
      savedRequestId: model.savedRequestId ?? undefined,
      savedTuning: modelTuning(model.tuning),
      options: model.options
        ? {
            choices: model.options.map(modelChoice),
            permissionModes: model.permissionModes.map(
              (permission) => permissions[permission],
            ),
          }
        : undefined,
      recovery:
        model.recoveryOperationId && current ? { model: current } : undefined,
    };
  }, [
    agentId,
    conversationId,
    native?.nativeSessionId,
    native?.snapshotId,
    operations,
  ]);
  const model = useScopedRead(key, read, 5000, agentId);

  function useReceipt(requestId: string | null): string | null {
    const read = useCallback(
      () =>
        requestId
          ? operations.modelResult(agentId, requestId)
          : Promise.resolve(null),
      [requestId],
    );
    const result = useScopedRead(requestId, read, 5000).result;
    return result.value?.requestId ?? null;
  }

  return useModelSelection(
    {
      view: model.result.value,
      readFailed: model.result.state === "error",
      loading: key !== null && model.result.state === "loading",
      refresh: model.refresh,
      update: model.update,
      save: async ({ tuning, ...request }) =>
        modelReceipt(
          await operations.modelSave({
            ...request,
            agentId,
            tuning: {
              effort: tuning.effort,
              speed: tuning.speed ? speedValues[tuning.speed] : undefined,
              permission_mode: tuning.permissionMode
                ? permissionValues[tuning.permissionMode]
                : undefined,
            },
          }),
        ),
      useReceipt,
      classify: chatRequestError,
    },
    conversationId ?? null,
    !conversationId,
    locale,
  );
}

function supplyChoice(source: CodexSource): SupplyChoice {
  return source === "local" ? { type: "existing" } : { type: "managed" };
}

async function readSupply(): Promise<CodexSource> {
  return (await desktop.start()).codexSource;
}

function useNativeSupply(
  source: CodexSource,
  applied: ConversationHeader["appliedSupply"],
  active: boolean,
  onSource: (source: CodexSource) => void,
): {
  state: SupplyState;
  setDraft: (mode: "managed" | "existing") => void;
  save: () => void;
  refresh: () => void;
} {
  const [draft, setDraft] = useState<CodexSource | null>(null);
  const [submission, setSubmission] = useState<"ready" | "saving" | "saved">(
    "ready",
  );
  const [saveError, setSaveError] = useState<string>();
  const [confirmed, setConfirmed] = useState<CodexSource>();
  const inFlight = useRef(false);
  const supply = useScopedRead(active ? "installation" : null, readSupply);
  const saved = confirmed ?? supply.result.value ?? source;
  const next = draft ?? saved;
  const state: SupplyState =
    supply.result.state === "ready" || submission === "saving"
      ? {
          type: "ready",
          saved: { choice: supplyChoice(saved) },
          applied,
          draft: supplyChoice(next),
          submission,
          saveError,
          stale: false,
          writable: true,
          saveable: next !== saved,
        }
      : { type: supply.result.state };

  async function save(): Promise<void> {
    if (state.type !== "ready" || !state.saveable || inFlight.current) return;
    inFlight.current = true;
    setSubmission("saving");
    setSaveError(undefined);
    try {
      await desktop.codexSource(next);
      const persisted = await readSupply();
      if (persisted !== next) throw new Error("Codex source changed");
      setConfirmed(persisted);
      setDraft(null);
      onSource(persisted);
      setSubmission("saved");
    } catch (failure) {
      setSubmission("ready");
      setSaveError(desktopError(failure));
    } finally {
      inFlight.current = false;
      void supply.refresh();
    }
  }

  return {
    state,
    setDraft: (mode): void => {
      if (inFlight.current) return;
      setSubmission("ready");
      setSaveError(undefined);
      setDraft(mode === "existing" ? "local" : "managed");
    },
    save: () => void save(),
    refresh: (): void => {
      setConfirmed(undefined);
      void supply.refresh();
    },
  };
}

function useRemoteSupply(
  operations: RemoteSupplyOperations | undefined,
  active: boolean,
  header: ConversationHeader,
  locale: string,
): Pick<SupplyProps, "state" | "onMode" | "onPath" | "onSave" | "onRead"> {
  const [draft, setDraft] = useState<HarnessSupplyChoice>();
  const [confirmed, setConfirmed] = useState<SavedHarnessSupply>();
  const [pending, setPending] = useState<string>();
  const [submission, setSubmission] = useState<"ready" | "saving" | "saved">(
    "ready",
  );
  const [saveError, setSaveError] = useState<string>();
  const busy = useRef(false);
  const read = useCallback(
    () => operations?.read() ?? Promise.resolve(undefined),
    [operations],
  );
  const { result: saved, refresh: refreshSaved } = useScopedRead(
    active ? header.agentId : null,
    read,
    undefined,
    header.agentId,
  );
  const readReceipt = useCallback(
    () =>
      pending && operations
        ? operations.result(pending)
        : Promise.resolve(null),
    [operations, pending],
  );
  const receipt = useScopedRead(
    active ? (pending ?? null) : null,
    readReceipt,
    5000,
  );
  const accepted =
    pending && receipt.result.value?.requestId === pending
      ? receipt.result.value
      : undefined;
  useEffect(() => {
    if (!accepted) return;
    setConfirmed(accepted);
    setDraft(undefined);
    setPending(undefined);
    setSaveError(undefined);
    setSubmission("saved");
    void refreshSaved();
  }, [accepted, refreshSaved]);

  const persisted = confirmed ?? saved.value;
  const choice = draft ?? persisted?.choice ?? { type: "managed" };
  const editable = !busy.current && !pending && saved.state === "ready";
  const saveable = Boolean(
    persisted &&
    editable &&
    harnessSupplyChoice.safeParse(choice).success &&
    !sameHarnessSupply(choice, persisted.choice),
  );

  async function save(): Promise<void> {
    if (!operations || !persisted || !saveable || busy.current) return;
    const requestId = crypto.randomUUID();
    busy.current = true;
    setSaveError(undefined);
    setSubmission("saving");
    try {
      const result = await operations.save({
        choice,
        requestId,
        expectedRequestId: persisted.requestId,
      });
      if (
        result.requestId !== requestId ||
        !sameHarnessSupply(result.choice, choice)
      ) {
        throw new Error("Invalid runtime setup receipt");
      }
      setConfirmed(result);
      setDraft(undefined);
      setSubmission("saved");
    } catch (failure) {
      const kind = chatRequestError(failure);
      if (kind !== "rejected") setPending(requestId);
      setSubmission("ready");
      setSaveError(requestErrorLabel(chatCopy(locale), kind));
    } finally {
      busy.current = false;
      void refreshSaved();
    }
  }

  function edit(value: HarnessSupplyChoice): void {
    if (!editable) return;
    setDraft(value);
    setSaveError(undefined);
    setSubmission("ready");
  }

  const state: SupplyState = persisted
    ? {
        type: "ready",
        saved: persisted,
        applied: header.appliedSupply,
        draft: choice,
        submission,
        saveError,
        stale: saved.state === "error",
        writable: editable,
        saveable,
      }
    : { type: saved.state === "error" ? "error" : "loading" };

  return {
    state,
    onMode: (mode: "managed" | "existing"): void =>
      edit(
        mode === "managed"
          ? { type: "managed" }
          : {
              type: "existing",
              path: choice.type === "existing" ? choice.path : "",
            },
      ),
    onPath: (path: string): void => edit({ type: "existing", path }),
    onSave: (): void => void save(),
    onRead: (): void => {
      setConfirmed(undefined);
      void refreshSaved();
      if (pending) void receipt.refresh();
    },
  };
}

export function useDesktopChatSettings(
  operations: ChatOperations,
  remote: boolean,
  agentId: string,
  header: ConversationHeader,
  source: CodexSource,
  onSource: (source: CodexSource) => void,
  opened: boolean,
  locale: string,
): {
  settingsPages: ChatSettingsPages;
  modelSelection: ModelSelectionControls;
} {
  const [page, onPageChange] = useState<ChatSettingsPage | null>(null);
  const conversationId = header.conversationId;
  const modelSelection = useNativeModel(operations, agentId, header, locale);
  const readPrompt = useCallback(
    () =>
      conversationId
        ? operations.systemPrompt(agentId, conversationId)
        : Promise.resolve(null),
    [agentId, conversationId, operations],
  );
  const prompt = useScopedRead(
    opened && page === "prompt" ? (conversationId ?? null) : null,
    readPrompt,
    undefined,
    agentId,
  );
  const evidence = instructionEvidenceCopy(locale);
  const supply = useNativeSupply(
    source,
    header.appliedSupply,
    !remote && opened && page === "supply",
    onSource,
  );
  const remoteSupply = useRemoteSupply(
    operations.supply,
    remote && opened && page === "supply",
    header,
    locale,
  );
  const supplyLabels = supplyCopy(locale);
  return {
    modelSelection,
    settingsPages: {
      page,
      onPageChange,
      backLabel: modelSelection.copy.back,
      supply: {
        title: supplyLabels.title,
        content: remote ? (
          <SupplyContent
            observation={header}
            copy={supplyLabels}
            {...remoteSupply}
          />
        ) : (
          <SupplyContent
            observation={header}
            copy={supplyLabels}
            state={supply.state}
            onMode={supply.setDraft}
            onSave={supply.save}
            onRead={supply.refresh}
          />
        ),
      },
      prompt: {
        title: chatCopy(locale).systemPrompt,
        content:
          !conversationId || prompt.result.state === "ready" ? (
            <InstructionEvidenceContent
              copy={evidence}
              prompt={prompt.result.value ?? null}
            />
          ) : (
            <InstructionEvidenceNotice
              copy={evidence}
              onRetry={
                prompt.result.state === "error"
                  ? (): void => void prompt.refresh()
                  : undefined
              }
            />
          ),
      },
    },
  };
}
