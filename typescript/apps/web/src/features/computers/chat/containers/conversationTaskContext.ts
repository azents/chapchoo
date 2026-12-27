import { useCallback, useEffect, useRef, useState } from "react";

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

export function useConversationTaskDraft(
  key: string,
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
    update(retained);
  }, [key, update]);
  return [draft, update];
}
