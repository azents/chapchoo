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
import { desktopChat } from "./desktopChat";
import { chatRequestError } from "./chatRequestError";
import type { ModelSelectionControls } from "@chapchoo/chat/components/ModelSelection";
import type {
  ModelRead,
  ModelSaveReceipt,
} from "@chapchoo/chat/containers/useModelSelection";
import type { SupplyChoice, SupplyState } from "@chapchoo/chat/supplyTypes";
import type { ChatSettingsPage, ChatSettingsPages } from "@chapchoo/chat/types";
import type { ConversationHeader } from "@chapchoo/web-core/conversation-types";
import type { CodexSource } from "./desktop";
import type { NativeModel } from "./desktopChat";

type Read<T> =
  { state: "loading" | "error"; value?: T } | { state: "ready"; value: T };

function useScopedRead<T>(
  key: string | null,
  read: () => Promise<T>,
  interval?: number,
): {
  result: Read<T>;
  refresh: () => Promise<void>;
  update: (change: (previous: T | undefined) => T | undefined) => void;
} {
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
    async function fetch(scope: string): Promise<void> {
      try {
        const value = await read();
        if (active) setData({ key: scope, result: { state: "ready", value } });
      } catch {
        if (active) setData({ key: scope, result: { state: "error" } });
      }
      if (active && interval)
        timer = window.setTimeout(() => void fetch(scope), interval);
    }
    void fetch(key);
    return (): void => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [attempt, interval, key, read]);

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
type NativeReceipt = Awaited<ReturnType<typeof desktopChat.modelSave>>;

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
  agentId: string,
  header: ConversationHeader,
  locale: string,
): ModelSelectionControls {
  const { conversationId, native } = header;
  const key = conversationId
    ? JSON.stringify([agentId, conversationId, native])
    : null;
  const read = useCallback(async (): Promise<ModelRead> => {
    const model = await desktopChat.model(agentId);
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
  }, [agentId, conversationId, native?.nativeSessionId, native?.snapshotId]);
  const model = useScopedRead(key, read, 5000);

  function useReceipt(requestId: string | null): string | null {
    const read = useCallback(
      () =>
        requestId
          ? desktopChat.modelResult(agentId, requestId)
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
          await desktopChat.modelSave({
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

export function useDesktopChatSettings(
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
  const modelSelection = useNativeModel(agentId, header, locale);
  const readPrompt = useCallback(
    () =>
      conversationId
        ? desktopChat.systemPrompt(agentId, conversationId)
        : Promise.resolve(null),
    [agentId, conversationId],
  );
  const prompt = useScopedRead(
    opened && page === "prompt" ? (conversationId ?? null) : null,
    readPrompt,
  );
  const evidence = instructionEvidenceCopy(locale);
  const supply = useNativeSupply(
    source,
    header.appliedSupply,
    opened && page === "supply",
    onSource,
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
        content: (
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
