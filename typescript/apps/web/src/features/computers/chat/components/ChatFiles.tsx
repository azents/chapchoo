"use client";

import {
  ActionIcon,
  Button,
  FileButton,
  Group,
  Image,
  Modal,
  Stack,
  Text,
  Tooltip,
} from "@mantine/core";
import { useLocale } from "next-intl";
import { useEffect, useRef, useState } from "react";
import classes from "./Chat.module.css";
import type { ChatProps } from "../types";
import type { ConversationMessageAttachment } from "@chapchoo/web-core/conversation-message-types";
import type { ReactElement } from "react";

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

type ComposerFileState = ChatProps["files"];

export function ComposerFilePicker({
  files,
}: {
  files: Pick<ComposerFileState, "add" | "openPicker" | "selecting">;
}): ReactElement {
  const label = useLocale().startsWith("ko") ? "파일 첨부" : "Attach files";
  const resetPicker = useRef<() => void>(null);
  return (
    <FileButton
      onChange={(selected) => {
        files.add(selected);
        resetPicker.current?.();
      }}
      resetRef={resetPicker}
      multiple
    >
      {(trigger) => (
        <Tooltip
          label={label}
          events={{ hover: true, focus: true, touch: false }}
        >
          <ActionIcon
            onClick={() => {
              if (files.openPicker()) {
                trigger.onClick();
              }
            }}
            type="button"
            variant="subtle"
            color="gray"
            size="2.75rem"
            className={classes.attach}
            disabled={!files.selecting}
            aria-label={label}
          >
            <svg
              width="1.25rem"
              height="1.25rem"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.6"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="m8 13 6-6a2.12 2.12 0 0 1 3 3l-7 7a3.54 3.54 0 0 1-5-5l8-8a4.95 4.95 0 0 1 7 7l-8 8" />
            </svg>
          </ActionIcon>
        </Tooltip>
      )}
    </FileButton>
  );
}

export function ComposerFiles({
  files,
}: {
  files: ComposerFileState;
}): ReactElement | null {
  const ko = useLocale().startsWith("ko");
  if (!files.selected.length && !files.error) {
    return null;
  }
  const errors = {
    unavailable: ko
      ? files.selected.length
        ? "이 대화에서는 지금 파일을 첨부할 수 없어요. 파일을 빼면 메시지를 보낼 수 있어요."
        : "이 대화에서는 지금 파일을 첨부할 수 없어요."
      : files.selected.length
        ? "File attachments are unavailable in this conversation. Remove the selected files to send your message."
        : "File attachments are unavailable in this conversation.",
    upload: ko
      ? "첨부를 올리지 못했습니다. 잠시 후 다시 보내세요."
      : "Could not upload the attachments. Try sending again.",
    fileBytes: ko
      ? "파일당 용량 한도를 초과했습니다. 더 작은 파일로 바꿔 주세요."
      : "An attachment exceeds the per-file limit. Replace it with a smaller file.",
    messageBytes: ko
      ? "첨부 파일의 총 용량이 메시지 한도를 초과했습니다. 파일 수를 줄여 주세요."
      : "The attachments exceed the total size limit for a message. Remove some files.",
    count: ko
      ? "메시지에 첨부할 수 있는 파일 수를 초과했습니다. 파일 수를 줄여 주세요."
      : "There are too many attachments for one message. Remove some files.",
  };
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
      {files.error ? (
        <Text size="xs" c="red" role="alert">
          {errors[files.error]}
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
  owner,
  files,
}: {
  access: AttachmentAccess;
  owner: { messageId: string } | { inputId: string };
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
      ...owner,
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
              original={
                "messageId" in owner ? url(selected, "original") : void 0
              }
              access={access}
              ko={ko}
            />
            {files.length > 1 && index != null ? (
              <Group justify="space-between">
                <Button
                  variant="subtle"
                  size="xs"
                  disabled={index === 0}
                  onClick={() => select(index - 1)}
                >
                  {ko ? "이전" : "Previous"}
                </Button>
                <Text size="xs">
                  {index + 1} / {files.length}
                </Text>
                <Button
                  variant="subtle"
                  size="xs"
                  disabled={index + 1 >= files.length}
                  onClick={() => select(index + 1)}
                >
                  {ko ? "다음" : "Next"}
                </Button>
              </Group>
            ) : null}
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
  original?: string;
  access: AttachmentAccess;
  ko: boolean;
}) {
  const [probe, setProbe] = useState<{
    url: string;
    result: "ready" | "image" | "missing" | "unavailable";
  }>();
  const [previewError, setPreviewError] = useState<
    "missing" | "unavailable" | null
  >(null);
  useEffect(() => {
    if (!original || access.power !== "running") {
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
          : response.headers.get("x-chapchoo-attachment") === "missing"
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
    original && access.power === "running" && probe?.url === original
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
          onError={() => {
            void fetch(preview, { method: "HEAD" })
              .then((response) => {
                setPreviewError(
                  response.headers.get("x-chapchoo-attachment") === "missing"
                    ? "missing"
                    : "unavailable",
                );
              })
              .catch(() => setPreviewError("unavailable"));
          }}
        />
      ) : previewError ? (
        <Text size="sm">
          {previewError === "missing"
            ? ko
              ? "저장된 미리보기가 없습니다."
              : "The saved preview is missing."
            : ko
              ? "미리보기를 불러올 수 없습니다."
              : "Saved preview is unavailable."}
        </Text>
      ) : null}
      {original ? (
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
      ) : null}
      {result === "missing" ? (
        <Text size="sm">
          {ko
            ? "원본을 찾을 수 없습니다."
            : "The shared original could not be found."}
        </Text>
      ) : null}
      {original &&
      (access.power === "unavailable" || result === "unavailable") ? (
        <Text size="sm">
          {ko
            ? "지금은 원본을 열 수 없습니다."
            : "The original is not available right now."}
        </Text>
      ) : null}
    </>
  );
}
