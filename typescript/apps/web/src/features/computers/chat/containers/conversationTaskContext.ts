import { useCallback, useEffect, useRef, useState } from "react";

export interface ConversationTaskContext {
  taskId: string;
  title: string;
}

const taskContexts = new Map<string, ConversationTaskContext>();
const drafts = new Map<string, string>();

interface FileDraft {
  key: string;
  conversationId?: string;
  files: File[];
  uploadIds: (string | null)[];
}

const emptyFiles: FileDraft = { key: "", files: [], uploadIds: [] };
const fileDrafts = new Map<string, FileDraft>();
const retainedDrafts = 20;

function storeDraft<T>(cache: Map<string, T>, key: string, value?: T): void {
  cache.delete(key);
  if (value !== void 0) {
    cache.set(key, value);
  }
  if (cache.size > retainedDrafts) {
    const oldest = cache.keys().next();
    if (!oldest.done) {
      cache.delete(oldest.value);
    }
  }
}

type FileDraftUpdate = FileDraft | ((previous: FileDraft) => FileDraft);

export function useConversationFileDraft(
  scope: string,
): [FileDraft, (change: FileDraftUpdate) => void] {
  const [, setDraft] = useState<FileDraft>();
  const update = useCallback(
    (change: FileDraftUpdate): void => {
      const previous = fileDrafts.get(scope) ?? emptyFiles;
      const next = typeof change === "function" ? change(previous) : change;
      storeDraft(fileDrafts, scope, next.files.length ? next : void 0);
      setDraft(next);
    },
    [scope],
  );
  return [fileDrafts.get(scope) ?? emptyFiles, update];
}

export function retainTaskContext(
  key: string,
  context: ConversationTaskContext,
): void {
  storeDraft(taskContexts, key, context);
}

export function useConversationTaskDraft(
  key: string,
  locale: string,
): [string, (change: string | ((previous: string) => string)) => void] {
  const [draft, setDraft] = useState("");
  const current = useRef("");
  const update = useCallback(
    (change: string | ((previous: string) => string)): void => {
      const next =
        typeof change === "string" ? change : change(current.current);
      current.current = next;
      storeDraft(drafts, key, next || void 0);
      setDraft(next);
    },
    [key],
  );
  useEffect(() => {
    const retained = drafts.get(key) ?? "";
    const context = taskContexts.get(key);
    taskContexts.delete(key);
    if (!context) {
      update(retained);
      return;
    }
    const label = locale.startsWith("ko") ? "관련 작업" : "Related task";
    const reference = `${label} · ${context.title} (${context.taskId})`;
    update(
      retained
        ? `${retained}

${reference}`
        : `${reference}

`,
    );
  }, [key, locale, update]);
  return [draft, update];
}
