import mime from "mime";
import { useEffect, useState } from "react";
import type { AttachmentAccess } from "../components/ChatFiles";

const maxVideoBytes = 25 * 1024 * 1024;

export function videoType(name: string, bytes?: number): string | undefined {
  if (!bytes || bytes > maxVideoBytes) return;
  const type = mime.getType(name);
  return type?.startsWith("video/") ? type : undefined;
}

type State =
  { kind: "loading" } | { kind: "failed" } | { kind: "ready"; url: string };

export interface VideoProps {
  state: State;
  fail: () => void;
  name: string;
  korean: boolean;
}

export function useVideoPreview({
  access,
  messageId,
  fileId,
  name,
  type,
  original,
}: {
  access: AttachmentAccess;
  messageId: string;
  fileId: string;
  name: string;
  type: string;
  original?: string;
}): VideoProps {
  const { native, conversationId } = access;
  const [state, setState] = useState<State>({ kind: "loading" });
  useEffect(() => {
    const abort = new AbortController();
    let url: string | undefined;
    const read = async (): Promise<Blob> => {
      if (native) return native.open(conversationId, messageId, fileId);
      if (!original) throw new Error("Missing original URL");
      const response = await fetch(original, { signal: abort.signal });
      const length = Number(response.headers.get("content-length"));
      if (
        !response.ok ||
        !Number.isSafeInteger(length) ||
        length <= 0 ||
        length > maxVideoBytes
      ) {
        await response.body?.cancel();
        throw new Error("Could not load video");
      }
      return response.blob();
    };
    void read()
      .then((blob) => {
        if (abort.signal.aborted) return;
        url = URL.createObjectURL(blob.slice(0, blob.size, type));
        setState({ kind: "ready", url });
      })
      .catch(() => {
        if (!abort.signal.aborted) setState({ kind: "failed" });
      });
    return () => {
      abort.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [native, conversationId, messageId, fileId, original, type]);
  return {
    state,
    name,
    korean: access.locale.startsWith("ko"),
    fail: () => setState({ kind: "failed" }),
  };
}
