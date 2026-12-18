import { useEffect, useRef, useState } from "react";
import type { SystemPromptCopy } from "../systemPromptCopy";
import type {
  SystemPromptEditor,
  SystemPromptProps,
} from "../systemPromptTypes";

interface Options {
  agentId: string;
  unavailable: boolean;
  mobile: boolean;
  copy: SystemPromptCopy;
  read: () => Promise<string>;
  write: (content: string) => Promise<void>;
}

export function useSystemPromptEditor(options: Options): SystemPromptProps {
  const [editor, setEditor] = useState<SystemPromptEditor>({ type: "closed" });
  const generation = useRef(0);
  const saving = useRef(false);
  const { agentId, copy, mobile, unavailable } = options;
  useEffect(
    () => () => {
      generation.current += 1;
    },
    [agentId],
  );

  async function load(): Promise<void> {
    if (saving.current || unavailable) return;
    const current = ++generation.current;
    setEditor({ type: "loading" });
    try {
      const content = await options.read();
      if (current === generation.current) {
        setEditor({ type: "editing", content, error: null });
      }
    } catch {
      if (current === generation.current) setEditor({ type: "readError" });
    }
  }

  async function save(): Promise<void> {
    if (saving.current || unavailable || editor.type !== "editing") return;
    const { content } = editor;
    if (new TextEncoder().encode(content).length > 16 * 1024) {
      setEditor({ type: "editing", content, error: copy.tooLong });
      return;
    }
    if (content.includes("\0")) {
      setEditor({ type: "editing", content, error: copy.nullCharacter });
      return;
    }
    saving.current = true;
    const current = generation.current;
    setEditor({ type: "saving", content });
    try {
      await options.write(content);
      if (current === generation.current) setEditor({ type: "closed" });
    } catch {
      if (current === generation.current) {
        setEditor({ type: "editing", content, error: copy.saveFailed });
      }
    } finally {
      saving.current = false;
    }
  }

  return {
    copy,
    mobile,
    unavailable,
    editor,
    onOpen: () => void load(),
    onRead: () => void load(),
    onSave: () => void save(),
    onClose: () => {
      if (saving.current) return;
      generation.current += 1;
      setEditor({ type: "closed" });
    },
    onChange: (content) => {
      setEditor((current) =>
        current.type === "editing"
          ? { type: "editing", content, error: null }
          : current,
      );
    },
  };
}
