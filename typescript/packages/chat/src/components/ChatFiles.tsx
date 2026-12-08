"use client";

import {
  ActionIcon,
  Button,
  FileButton,
  Image,
  Loader,
  Modal,
  Progress,
  Stack,
  Text,
  Tooltip,
} from "@mantine/core";
import { useEffect, useRef, useState } from "react";
import classes from "./Chat.module.css";
import styles from "./ChatFiles.module.css";
import type { ChatProps } from "../types";
import type { ConversationMessageAttachment } from "@chapchoo/web-core/conversation-message-types";
import type { ReactElement } from "react";

const safeImage = new Set([
  "image/png",
  "image/jpeg",
  "image/webp",
  "image/gif",
]);

const visibleFiles = 2;
const paths = {
  file: "M6 3h8l4 4v14H6V3Zm8 0v5h4M9 12h6m-6 4h6",
  image: "M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 4M15 9h.01",
  left: "m15 5-7 7 7 7",
  right: "m9 5 7 7-7 7",
  external: "M13 5h6v6m0-6-9 9m8-1v6H5V6h6",
  download: "M12 3v12m-4-4 4 4 4-4M4 16v4h16v-4",
  warning: "M12 8v5m0 3h.01M3 20l9-16 9 16H3Z",
  remove: "m6 6 12 12M18 6 6 18",
};
function FileIcon({ name }: { name: keyof typeof paths }): ReactElement {
  return (
    <svg
      width="1.25rem"
      height="1.25rem"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.65"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={paths[name]} />
    </svg>
  );
}
function extension(name: string): string {
  return /\.([a-z0-9]{1,10})$/i.exec(name)?.[1]?.toUpperCase() ?? "";
}
function imageName(name: string): boolean {
  return /^(?:JPE?G|PNG|WEBP|GIF)$/.test(extension(name));
}
function sizeLabel(size: number, locale: string): string {
  const [value, unit] =
    size >= 1e6
      ? [size / 1e6, "MB"]
      : size >= 1000
        ? [size / 1000, "KB"]
        : [size, "B"];
  return `${new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(value)} ${unit}`;
}
function FileLabel({
  name,
  size,
  locale,
}: {
  name: string;
  size?: number;
  locale: string;
}): ReactElement {
  const meta = [extension(name), size == null ? "" : sizeLabel(size, locale)]
    .filter(Boolean)
    .join(" · ");
  return (
    <span className={styles.details}>
      <strong>{name}</strong>
      {meta ? <small>{meta}</small> : null}
    </span>
  );
}
function FileThumb({
  src,
  image,
}: {
  src?: string;
  image: boolean;
}): ReactElement {
  const [failed, setFailed] = useState<string>();
  return src && failed !== src ? (
    <Image
      src={src}
      alt=""
      loading="lazy"
      className={styles.thumbnail}
      onError={() => setFailed(src)}
    />
  ) : (
    <span className={styles.glyph}>
      <FileIcon name={image ? "image" : "file"} />
    </span>
  );
}
function LocalFileThumb({ file }: { file: File }): ReactElement {
  const [src, setSrc] = useState<string>();
  const image = safeImage.has(file.type);
  useEffect(() => {
    if (!image) {
      return;
    }
    const url = URL.createObjectURL(file);
    setSrc(url);
    return () => URL.revokeObjectURL(url);
  }, [file, image]);
  return <FileThumb src={src} image={image} />;
}

type ComposerFileState = ChatProps["files"];

export function ComposerFilePicker({
  files,
  locale,
}: {
  files: Pick<ComposerFileState, "add" | "openPicker" | "selecting">;
  locale: string;
}): ReactElement {
  const label = locale.startsWith("ko") ? "파일 첨부" : "Attach files";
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
  focusComposer,
  locale,
}: {
  files: ComposerFileState;
  focusComposer: () => void;
  locale: string;
}): ReactElement | null {
  const ko = locale.startsWith("ko");
  const [showAll, setShowAll] = useState(false);
  const moreButton = useRef<HTMLButtonElement>(null);
  const listClose = useRef<HTMLButtonElement>(null);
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
  const rows = (selected: File[]): ReactElement[] =>
    selected.map((file, index) => (
      <li className={styles.row} key={`${file.name}:${file.size}:${index}`}>
        <LocalFileThumb file={file} />
        <FileLabel name={file.name} size={file.size} locale={locale} />
        <ActionIcon
          variant="subtle"
          size="2.75rem"
          disabled={!files.selecting}
          aria-label={ko ? `${file.name} 삭제` : `Remove ${file.name}`}
          onClick={() => {
            if (showAll) {
              listClose.current?.focus();
            }
            files.remove(index);
            if (files.selected.length === 1) {
              setShowAll(false);
            }
          }}
        >
          <FileIcon name="remove" />
        </ActionIcon>
      </li>
    ));
  const extra = files.selected.length - visibleFiles;
  const label = ko ? "선택한 첨부 파일" : "Selected attachments";
  return (
    <Stack gap="xs">
      {files.selected.length ? (
        <div className={styles.draftFiles}>
          <ul className={styles.cards} aria-label={label}>
            {rows(files.selected.slice(0, visibleFiles))}
          </ul>
          {extra > 0 ? (
            <Button
              ref={moreButton}
              variant="subtle"
              className={styles.more}
              onClick={() => setShowAll(true)}
            >
              {ko ? `+${extra}개 더 보기` : `+${extra} more`}
            </Button>
          ) : null}
        </div>
      ) : null}
      {files.error ? (
        <Text size="xs" c="red" role="alert">
          {errors[files.error]}
        </Text>
      ) : null}
      {files.uploadProgress ? (
        <div className={styles.cards} role="status">
          <Text size="xs">
            {files.uploadProgress.completed === files.uploadProgress.total
              ? ko
                ? "업로드 완료 · 메시지 접수 중"
                : "Uploads complete · Waiting for message acceptance"
              : ko
                ? "첨부 파일 올리는 중"
                : "Uploading attachments"}{" "}
            · {files.uploadProgress.completed} / {files.uploadProgress.total}
          </Text>
          <Progress
            size="xs"
            value={
              (100 * files.uploadProgress.completed) /
              files.uploadProgress.total
            }
            aria-label={ko ? "완료된 파일 수" : "Files uploaded"}
          />
        </div>
      ) : null}
      <Modal
        opened={showAll && files.selected.length > 0}
        onClose={() => setShowAll(false)}
        returnFocus={false}
        onExitTransitionEnd={() => {
          if (moreButton.current) {
            moreButton.current.focus();
          } else {
            focusComposer();
          }
        }}
        centered
        title={label}
        closeButtonProps={{
          ref: listClose,
          "aria-label": ko ? "첨부 파일 닫기" : "Close attachments",
        }}
        classNames={{ content: styles.modal, header: styles.modalHeader }}
      >
        <ul className={styles.allFiles}>{rows(files.selected)}</ul>
      </Modal>
    </Stack>
  );
}

export type AttachmentOwner = { messageId: string } | { inputId: string };
export type AttachmentKind = "original" | "preview";

export interface AttachmentAccess {
  locale: string;
  conversationId: string;
  power: "running" | "stopped" | "starting" | "unavailable";
  address: (
    conversationId: string,
    owner: AttachmentOwner,
    attachmentId: string,
    kind: AttachmentKind,
  ) => string;
  start?: () => void;
}

export function ChatFiles({
  access,
  owner,
  files,
}: {
  access: AttachmentAccess;
  owner: AttachmentOwner;
  files: ConversationMessageAttachment[];
}): ReactElement {
  const [view, setView] = useState<
    { type: "list" } | { type: "file"; id: string } | null
  >(null);
  const locale = access.locale;
  const ko = locale.startsWith("ko");
  const label = ko ? "첨부 파일" : "Attachments";
  const index =
    view?.type === "file" ? files.findIndex((file) => file.id === view.id) : -1;
  const selected = files[index];
  const url = (
    file: ConversationMessageAttachment,
    kind: AttachmentKind,
  ): string => access.address(access.conversationId, owner, file.id, kind);
  const move = (delta: number): void => {
    const next = files[index + delta];
    if (next) {
      setView({ type: "file", id: next.id });
    }
  };
  const rows = (items: ConversationMessageAttachment[]): ReactElement[] =>
    items.map((file) => (
      <li key={file.id}>
        <button
          type="button"
          className={styles.row}
          aria-label={file.displayName}
          onClick={() => setView({ type: "file", id: file.id })}
        >
          <FileThumb
            src={file.hasSavedPreview ? url(file, "preview") : void 0}
            image={file.hasSavedPreview || imageName(file.displayName)}
          />
          <FileLabel name={file.displayName} locale={locale} />
          <FileIcon name="right" />
        </button>
      </li>
    ));
  const extra = files.length - visibleFiles;
  return (
    <>
      <div className={styles.messageFiles}>
        <ul className={styles.cards} aria-label={label}>
          {rows(files.slice(0, visibleFiles))}
        </ul>
        {extra > 0 ? (
          <Button
            variant="subtle"
            className={styles.more}
            onClick={() => setView({ type: "list" })}
          >
            {ko ? `+${extra}개 더 보기` : `+${extra} more`}
          </Button>
        ) : null}
      </div>
      <Modal
        opened={view?.type === "list" || Boolean(selected)}
        onClose={() => setView(null)}
        title={label}
        centered
        size="35rem"
        classNames={{ content: styles.modal, header: styles.modalHeader }}
        closeButtonProps={{
          "aria-label": ko ? "첨부 파일 닫기" : "Close attachments",
        }}
        overlayProps={{ backgroundOpacity: 0.58, blur: 3 }}
        onKeyDown={(event) => {
          if (
            !selected ||
            (event.key !== "ArrowLeft" && event.key !== "ArrowRight")
          ) {
            return;
          }
          event.preventDefault();
          move(event.key === "ArrowLeft" ? -1 : 1);
        }}
      >
        {view?.type === "list" ? (
          <ul className={styles.allFiles}>{rows(files)}</ul>
        ) : selected ? (
          <FileDetail
            key={`${selected.id}:${access.power}`}
            file={selected}
            position={index}
            count={files.length}
            preview={
              selected.hasSavedPreview ? url(selected, "preview") : void 0
            }
            original={"messageId" in owner ? url(selected, "original") : void 0}
            access={access}
            locale={locale}
            move={move}
          />
        ) : null}
      </Modal>
    </>
  );
}

function FileDetail({
  file,
  position,
  count,
  preview,
  original,
  access,
  locale,
  move,
}: {
  file: ConversationMessageAttachment;
  position: number;
  count: number;
  preview?: string;
  original?: string;
  access: AttachmentAccess;
  locale: string;
  move: (offset: number) => void;
}): ReactElement {
  const ko = locale.startsWith("ko");
  const swipe = useRef<{ x: number; y: number } | null>(null);
  const suppressClick = useRef(false);
  const heading = useRef<HTMLDivElement>(null);
  useEffect(() => {
    heading.current?.focus({ preventScroll: true });
  }, []);
  const [probe, setProbe] = useState<{
    url: string;
    result: "ready" | "image" | "missing" | "unavailable";
    bytes?: number;
  }>();
  const [failedPreview, setFailedPreview] = useState<string>();
  const [previewFailure, setPreviewFailure] = useState<{
    url: string;
    kind: "missing" | "unavailable";
  }>();
  useEffect(() => {
    if (!preview || failedPreview !== preview) {
      return;
    }
    const abort = new AbortController();
    void fetch(preview, { method: "HEAD", signal: abort.signal })
      .then((response) => {
        if (!abort.signal.aborted) {
          setPreviewFailure({
            url: preview,
            kind:
              response.headers.get("x-chapchoo-attachment") === "missing"
                ? "missing"
                : "unavailable",
          });
        }
      })
      .catch(() => {
        if (!abort.signal.aborted) {
          setPreviewFailure({ url: preview, kind: "unavailable" });
        }
      });
    return () => abort.abort();
  }, [preview, failedPreview]);
  useEffect(() => {
    if (!original || access.power !== "running") {
      return;
    }
    const abort = new AbortController();
    const check = async (): Promise<void> => {
      try {
        const response = await fetch(original, {
          method: "HEAD",
          signal: abort.signal,
        });
        const type = response.headers.get("content-type")?.split(";")[0] ?? "";
        const length = response.headers.get("content-length");
        const bytes =
          length !== null && /^\d+$/.test(length) ? Number(length) : NaN;
        const result = response.ok
          ? safeImage.has(type)
            ? "image"
            : "ready"
          : response.headers.get("x-chapchoo-attachment") === "missing"
            ? "missing"
            : "unavailable";
        if (!abort.signal.aborted) {
          setProbe({
            url: original,
            result,
            bytes: response.ok && Number.isSafeInteger(bytes) ? bytes : void 0,
          });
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
  const observed =
    original && access.power === "running" && probe?.url === original
      ? probe
      : void 0;
  const result = observed?.result;
  const image =
    result === "image" ||
    Boolean(preview) ||
    (result !== "ready" && imageName(file.displayName));
  const openLabel = ko ? "원본 열기" : "Open original";
  const actionLabel =
    result === "image" || (result !== "ready" && image)
      ? openLabel
      : ko
        ? "다운로드"
        : "Download";
  const thumbnail =
    preview && failedPreview !== preview ? (
      <Image
        src={preview}
        alt={file.displayName}
        className={styles.preview}
        onError={() => setFailedPreview(preview)}
      />
    ) : null;
  const inlineOriginal = original && result === "image" && thumbnail;
  const notice = !original
    ? null
    : result === "missing"
      ? ko
        ? "원본 파일을 찾을 수 없어요"
        : "The shared original could not be found."
      : access.power === "stopped"
        ? ko
          ? "컴퓨터가 꺼져 있어요"
          : "The Computer is off."
        : access.power === "starting"
          ? ko
            ? "컴퓨터를 켜는 중이에요"
            : "The Computer is starting."
          : access.power === "unavailable" || result === "unavailable"
            ? ko
              ? "지금은 원본을 열 수 없어요"
              : "The original is not available right now."
            : null;
  const placeholder = image
    ? preview && failedPreview === preview && previewFailure?.url !== preview
      ? ko
        ? "미리보기를 확인하는 중이에요"
        : "Checking the saved preview"
      : previewFailure?.url === preview &&
          previewFailure?.kind === "unavailable"
        ? ko
          ? "미리보기를 불러올 수 없어요"
          : "Saved preview is unavailable."
        : ko
          ? "미리보기가 없어요"
          : "No saved preview"
    : extension(file.displayName) || (ko ? "파일" : "File");
  return (
    <div className={styles.viewer}>
      <div className={styles.carousel} data-single={count === 1 || void 0}>
        {count > 1 ? (
          <ActionIcon
            variant="default"
            size="2.75rem"
            aria-label={ko ? "이전 파일" : "Previous file"}
            disabled={position === 0}
            onClick={() => move(-1)}
          >
            <FileIcon name="left" />
          </ActionIcon>
        ) : null}
        <div
          className={styles.stage}
          onTouchStart={(event) => {
            const touch = event.touches[0];
            suppressClick.current = false;
            swipe.current = touch
              ? { x: touch.clientX, y: touch.clientY }
              : null;
          }}
          onTouchCancel={() => {
            swipe.current = null;
          }}
          onTouchEnd={(event) => {
            const from = swipe.current;
            swipe.current = null;
            const touch = event.changedTouches[0];
            if (count < 2 || !from || !touch) {
              return;
            }
            const dx = touch.clientX - from.x;
            const dy = touch.clientY - from.y;
            if (Math.abs(dx) > 38 && Math.abs(dx) > Math.abs(dy)) {
              suppressClick.current = true;
              move(dx < 0 ? 1 : -1);
            }
          }}
        >
          {inlineOriginal ? (
            <a
              className={styles.previewLink}
              href={original}
              target="_blank"
              rel="noopener noreferrer"
              aria-label={openLabel}
              onPointerDown={(event) => {
                if (event.pointerType !== "touch") {
                  suppressClick.current = false;
                }
              }}
              onClick={(event) => {
                if (event.detail > 0 && suppressClick.current) {
                  event.preventDefault();
                }
                suppressClick.current = false;
              }}
            >
              {thumbnail}
              <span className={styles.expand}>
                <FileIcon name="external" />
              </span>
            </a>
          ) : (
            (thumbnail ?? (
              <div className={styles.placeholder}>
                <FileIcon name={image ? "image" : "file"} />
                <span>{placeholder}</span>
              </div>
            ))
          )}
        </div>
        {count > 1 ? (
          <ActionIcon
            variant="default"
            size="2.75rem"
            aria-label={ko ? "다음 파일" : "Next file"}
            disabled={position + 1 === count}
            onClick={() => move(1)}
          >
            <FileIcon name="right" />
          </ActionIcon>
        ) : null}
      </div>
      {count > 1 ? (
        <span className={styles.position} aria-live="polite">
          {position + 1} / {count}
        </span>
      ) : null}
      <div ref={heading} tabIndex={-1}>
        <FileLabel
          name={file.displayName}
          size={observed?.bytes}
          locale={locale}
        />
      </div>
      {notice ? (
        <div
          className={styles.feedback}
          data-missing={result === "missing" || void 0}
          role="status"
        >
          <FileIcon name="warning" />
          <div>
            <strong>{notice}</strong>
            {access.power === "stopped" ? (
              <Text size="xs">
                {ko
                  ? "원본을 보거나 다운로드하려면 컴퓨터를 켜야 해요."
                  : "Turn on the Computer to open or download the original."}
              </Text>
            ) : null}
          </div>
          {access.power === "stopped" && access.start ? (
            <Button variant="default" size="compact-sm" onClick={access.start}>
              {ko ? "켜기" : "Turn on Computer"}
            </Button>
          ) : null}
        </div>
      ) : null}
      {original && !inlineOriginal && result !== "missing" ? (
        <div className={styles.actions}>
          {result === "image" || result === "ready" ? (
            <Button
              component="a"
              href={original}
              target={result === "image" ? "_blank" : void 0}
              rel="noopener noreferrer"
              leftSection={
                <FileIcon name={result === "image" ? "external" : "download"} />
              }
            >
              {actionLabel}
            </Button>
          ) : (
            <Button
              disabled
              leftSection={
                access.power === "running" && !result ? (
                  <Loader size="xs" />
                ) : (
                  <FileIcon name={image ? "external" : "download"} />
                )
              }
            >
              {actionLabel}
            </Button>
          )}
        </div>
      ) : null}
    </div>
  );
}
