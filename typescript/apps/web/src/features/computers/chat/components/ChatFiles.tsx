"use client";

import {
  Button,
  FileButton,
  Group,
  Image,
  Modal,
  Stack,
  Text,
} from "@mantine/core";
import { useLocale } from "next-intl";
import { useEffect, useState } from "react";
import type { ChatProps } from "../types";
import type { ConversationMessageAttachment } from "@chapchoo/web-core/conversation-message-types";

const safeImage = new Set([
  "image/png",
  "image/jpeg",
  "image/webp",
  "image/gif",
]);

function FileThumb({ file }: { file: File }) {
  const [src, setSrc] = useState<string>();
  useEffect(() => {
    if (!safeImage.has(file.type)) {
      return;
    }
    const url = URL.createObjectURL(file);
    setSrc(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);
  return src ? <Image src={src} alt="" w={24} h={24} radius="xs" /> : null;
}

export function ComposerFiles({
  files,
}: {
  files: NonNullable<ChatProps["files"]>;
}) {
  const ko = useLocale().startsWith("ko");
  return (
    <Stack gap="xs">
      {files.selected.length ? (
        <Group gap="xs">
          {files.selected.map((file, index) => (
            <Group gap={4} key={`${file.name}:${file.size}:${index}`}>
              <FileThumb file={file} />
              <Text size="xs" title={file.name} lineClamp={1}>
                {file.name}
              </Text>
              <Button
                variant="subtle"
                size="compact-xs"
                disabled={!files.selecting}
                aria-label={ko ? `${file.name} 삭제` : `Remove ${file.name}`}
                onClick={() => files.remove(index)}
              >
                ×
              </Button>
            </Group>
          ))}
        </Group>
      ) : null}
      <FileButton onChange={files.add} multiple>
        {(trigger) => (
          <Button
            {...trigger}
            variant="subtle"
            size="compact-xs"
            disabled={!files.selecting}
          >
            {ko ? "파일 첨부" : "Attach files"}
          </Button>
        )}
      </FileButton>
      {files.failed ? (
        <Text size="xs" c="red" role="alert">
          {ko
            ? "첨부를 올리지 못했습니다. 파일과 용량을 확인한 뒤 다시 보내세요."
            : "Could not upload the attachments. Check the files and their sizes before trying again."}
        </Text>
      ) : null}
    </Stack>
  );
}

export interface AttachmentAccess {
  basePath: string;
  agentId: string;
  conversationId: string;
  power: "running" | "stopped" | "unavailable";
  start?: () => void;
}

export function ChatFiles({
  access,
  messageId,
  files,
}: {
  access: AttachmentAccess;
  messageId: string;
  files: ConversationMessageAttachment[];
}) {
  const [index, select] = useState<number | null>(null);
  const ko = useLocale().startsWith("ko");
  const selected = index === null ? void 0 : files[index];
  const url = (
    file: ConversationMessageAttachment,
    kind: "original" | "preview",
  ) => {
    const query = new URLSearchParams({
      agentId: access.agentId,
      conversationId: access.conversationId,
      messageId,
      attachmentId: file.id,
    });
    return `${access.basePath}/api/chat-attachments/${kind}?${query}`;
  };
  return (
    <>
      <Group gap="xs">
        {files.slice(0, 2).map((file, position) => (
          <Button
            key={file.id}
            variant="light"
            size="compact-sm"
            onClick={() => select(position)}
          >
            {file.displayName}
          </Button>
        ))}
        {files.length > 2 ? (
          <Button variant="subtle" size="compact-sm" onClick={() => select(2)}>
            {ko
              ? `+${files.length - 2}개 더 보기`
              : `+${files.length - 2} more`}
          </Button>
        ) : null}
      </Group>
      <Modal
        opened={selected != null}
        onClose={() => select(null)}
        title={selected?.displayName}
        centered
        size="lg"
      >
        {selected ? (
          <Stack>
            <FileDetail
              key={selected.id}
              preview={
                selected.hasSavedPreview ? url(selected, "preview") : void 0
              }
              original={url(selected, "original")}
              access={access}
              ko={ko}
            />
            <Group gap="xs">
              {files.map((file, position) => (
                <Button
                  key={file.id}
                  size="compact-xs"
                  variant={position === index ? "filled" : "light"}
                  onClick={() => select(position)}
                >
                  {file.displayName}
                </Button>
              ))}
            </Group>
          </Stack>
        ) : null}
      </Modal>
    </>
  );
}

function FileDetail({
  preview,
  original,
  access,
  ko,
}: {
  preview?: string;
  original: string;
  access: AttachmentAccess;
  ko: boolean;
}) {
  const [probe, setProbe] = useState<{
    url: string;
    result: "ready" | "image" | "missing" | "unavailable";
  }>();
  const [previewError, setPreviewError] = useState(false);
  useEffect(() => {
    if (access.power !== "running") {
      return;
    }
    const abort = new AbortController();
    const check = async () => {
      try {
        const response = await fetch(original, {
          method: "HEAD",
          signal: abort.signal,
        });
        const type = response.headers.get("content-type") ?? "";
        const result = response.ok
          ? safeImage.has(type)
            ? "image"
            : "ready"
          : response.status === 404
            ? "missing"
            : "unavailable";
        if (!abort.signal.aborted) {
          setProbe({ url: original, result });
        }
      } catch {
        if (!abort.signal.aborted) {
          setProbe({ url: original, result: "unavailable" });
        }
      }
    };
    void check();
    return () => abort.abort();
  }, [original, access.power]);
  const result =
    access.power === "running" && probe?.url === original
      ? probe.result
      : void 0;
  return (
    <>
      {preview && !previewError ? (
        <Image
          src={preview}
          alt=""
          mah="40vh"
          fit="contain"
          onError={() => setPreviewError(true)}
        />
      ) : previewError ? (
        <Text size="sm">
          {ko
            ? "미리보기를 불러올 수 없습니다."
            : "Saved preview is unavailable."}
        </Text>
      ) : null}
      <Group>
        {access.power === "stopped" ? (
          <>
            <Text size="sm">
              {ko ? "Computer가 꺼져 있습니다." : "The Computer is off."}
            </Text>
            <Button size="xs" disabled={!access.start} onClick={access.start}>
              {ko ? "Computer 켜기" : "Turn on Computer"}
            </Button>
          </>
        ) : null}
        {result === "image" || result === "ready" ? (
          <Button
            component="a"
            href={original}
            target={result === "image" ? "_blank" : void 0}
            rel="noopener noreferrer"
          >
            {result === "image"
              ? ko
                ? "원본 열기"
                : "Open original"
              : ko
                ? "다운로드"
                : "Download"}
          </Button>
        ) : (
          <Button disabled>{ko ? "원본 열기" : "Open original"}</Button>
        )}
      </Group>
      {result === "missing" ? (
        <Text size="sm">
          {ko
            ? "원본을 찾을 수 없습니다."
            : "The shared original could not be found."}
        </Text>
      ) : null}
      {access.power === "unavailable" || result === "unavailable" ? (
        <Text size="sm">
          {ko
            ? "지금은 원본을 열 수 없습니다."
            : "The original is not available right now."}
        </Text>
      ) : null}
    </>
  );
}
