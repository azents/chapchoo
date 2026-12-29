"use client";

import {
  ActionIcon,
  Button,
  FileButton,
  Group,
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
const maxVideoBytes = 25 * 1024 * 1024;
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
    reselect: ko
      ? "이 첨부 목록은 더 이상 보낼 수 없습니다. 파일을 빼고 다시 선택해 주세요. 작성한 메시지는 그대로 남아 있습니다."
      : "These attachments can no longer be sent. Remove them and select the files again. Your message draft is unchanged.",
    unavailable: ko
      ? files.selected.length
        ? "이 대화에서는 지금 파일을 첨부할 수 없어요. 파일을 빼면 메시지를 보낼 수 있어요."
        : "이 대화에서는 지금 파일을 첨부할 수 없어요."
      : files.selected.length
        ? "File attachments are unavailable in this conversation. Remove the selected files to send your message."
        : "File attachments are unavailable in this conversation.",
    upload: files.failedNames
      ? ko
        ? "첨부를 올리지 못했습니다. 실패한 파일을 빼고 다시 선택해 주세요."
        : "Could not upload the attachments. Remove the failed files and select them again."
      : ko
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
          {files.failedNames?.length
            ? ` (${files.failedNames.join(", ")})`
            : ""}
        </Text>
      ) : null}
      {files.uploadProgress ? (
        <div className={styles.cards} role="status">
          <Text size="xs">
            {files.uploadProgress.completed === files.uploadProgress.total
              ? ko
                ? "파일 업로드 완료"
                : "Uploads complete"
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

type PreviewReader = (
  conversationId: string,
  owner: AttachmentOwner,
  attachmentId: string,
) => Promise<Blob>;
type OriginalSelector<Result> = (
  conversationId: string,
  messageId: string,
  attachmentId: string,
) => Promise<Result>;
type OriginalResult = "ready" | "image" | "missing" | "unavailable";

export interface NativeAttachmentAccess {
  preview: PreviewReader;
  probe: (
    conversationId: string,
    messageId: string,
    attachmentId: string,
  ) => Promise<{ result: OriginalResult; bytes?: number }>;
  open: OriginalSelector<Blob>;
  save: OriginalSelector<void>;
}

export type AttachmentAccess = {
  locale: string;
  conversationId: string;
  power: "running" | "stopped" | "starting" | "unavailable";
  start?: () => void;
} & (
  | {
      address: (
        conversationId: string,
        owner: AttachmentOwner,
        attachmentId: string,
        kind: AttachmentKind,
      ) => string;
      native?: never;
    }
  | {
      address?: never;
      native: NativeAttachmentAccess;
    }
);

function useNativePreview(
  access: AttachmentAccess,
  owner: AttachmentOwner,
  file: ConversationMessageAttachment,
): { url?: string; error?: "missing" | "unavailable" } {
  const read = access.native?.preview;
  const conversationId = access.conversationId;
  const { id, hasSavedPreview } = file;
  const messageId = "messageId" in owner ? owner.messageId : undefined;
  const inputId = "inputId" in owner ? owner.inputId : undefined;
  const key = JSON.stringify([conversationId, messageId, inputId, id]);
  const [cached, setCached] = useState<{
    key: string;
    url?: string;
    error?: "missing" | "unavailable";
  }>();
  useEffect(() => {
    if (!read || !hasSavedPreview || (!messageId && !inputId)) {
      return;
    }
    let cancelled = false;
    let url: string | undefined;
    void read(
      conversationId,
      messageId ? { messageId } : { inputId: inputId ?? "" },
      id,
    )
      .then((blob) => {
        if (!cancelled) {
          url = URL.createObjectURL(blob);
          setCached({ key, url });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setCached({
            key,
            error: error === "not_found" ? "missing" : "unavailable",
          });
        }
      });
    return () => {
      cancelled = true;
      if (url) URL.revokeObjectURL(url);
    };
  }, [read, conversationId, messageId, inputId, id, key, hasSavedPreview]);
  return hasSavedPreview && cached?.key === key ? cached : {};
}

function MessageFileThumb({
  access,
  owner,
  file,
}: {
  access: AttachmentAccess;
  owner: AttachmentOwner;
  file: ConversationMessageAttachment;
}): ReactElement {
  const native = useNativePreview(access, owner, file);
  const src = file.hasSavedPreview
    ? (native.url ??
      access.address?.(access.conversationId, owner, file.id, "preview"))
    : undefined;
  return (
    <FileThumb
      src={src}
      image={file.hasSavedPreview || imageName(file.displayName)}
    />
  );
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
  const [originalImage, setOriginalImage] = useState<{
    id: string;
    image: Blob;
  }>();
  const locale = access.locale;
  const ko = locale.startsWith("ko");
  const label = ko ? "첨부 파일" : "Attachments";
  const index =
    view?.type === "file" ? files.findIndex((file) => file.id === view.id) : -1;
  const selected = files[index];
  const zoomed = selected?.id === originalImage?.id ? originalImage : undefined;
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
          <MessageFileThumb access={access} owner={owner} file={file} />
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
        onClose={() => {
          if (zoomed) setOriginalImage(undefined);
          else setView(null);
        }}
        title={zoomed && selected ? selected.displayName : label}
        centered
        size={zoomed ? "min(88vw, 72rem)" : "35rem"}
        classNames={
          zoomed
            ? undefined
            : { content: styles.modal, header: styles.modalHeader }
        }
        closeButtonProps={{
          "aria-label": zoomed
            ? ko
              ? "원본 닫기"
              : "Close original"
            : ko
              ? "첨부 파일 닫기"
              : "Close attachments",
        }}
        overlayProps={{ backgroundOpacity: 0.58, blur: 3 }}
        onKeyDown={(event) => {
          if (
            event.target instanceof HTMLVideoElement ||
            zoomed ||
            !selected ||
            (event.key !== "ArrowLeft" && event.key !== "ArrowRight")
          ) {
            return;
          }
          event.preventDefault();
          move(event.key === "ArrowLeft" ? -1 : 1);
        }}
      >
        {zoomed && selected ? (
          <OriginalImageViewer
            image={zoomed.image}
            title={selected.displayName}
            korean={ko}
          />
        ) : view?.type === "list" ? (
          <ul className={styles.allFiles}>{rows(files)}</ul>
        ) : selected ? (
          <FileDetail
            key={`${selected.id}:${access.power}`}
            file={selected}
            position={index}
            count={files.length}
            owner={owner}
            access={access}
            locale={locale}
            move={move}
            onOpenImage={(image) =>
              setOriginalImage({ id: selected.id, image })
            }
          />
        ) : null}
      </Modal>
    </>
  );
}

function OriginalImageViewer({
  image,
  title,
  korean,
}: {
  image: Blob;
  title: string;
  korean: boolean;
}): ReactElement {
  const [zoom, setZoom] = useState(100);
  const [failed, setFailed] = useState(false);
  const viewport = useRef<HTMLDivElement>(null);
  useEffect(() => viewport.current?.focus({ preventScroll: true }), []);
  return (
    <Stack gap="sm">
      <Group justify="end" gap="xs">
        <Button
          variant="subtle"
          size="compact-sm"
          disabled={zoom === 100}
          onClick={() => setZoom(zoom - 50)}
        >
          {korean ? "축소" : "Zoom out"}
        </Button>
        <Text size="sm" aria-live="polite">
          {zoom}%
        </Text>
        <Button
          variant="subtle"
          size="compact-sm"
          disabled={zoom === 400}
          onClick={() => setZoom(zoom + 50)}
        >
          {korean ? "확대" : "Zoom in"}
        </Button>
      </Group>
      {failed ? (
        <Text role="alert">
          {korean
            ? "원본 이미지를 표시할 수 없습니다."
            : "Could not display the original image."}
        </Text>
      ) : (
        <div
          ref={viewport}
          className={styles.originalViewport}
          role="region"
          aria-label={title}
          tabIndex={0}
        >
          <OriginalImage
            image={image}
            title={title}
            zoom={zoom}
            onError={() => setFailed(true)}
          />
        </div>
      )}
    </Stack>
  );
}

function OriginalImage({
  image,
  title,
  zoom,
  onError,
}: {
  image: Blob;
  title: string;
  zoom: number;
  onError: () => void;
}): ReactElement {
  const element = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const url = URL.createObjectURL(image);
    if (element.current) element.current.src = url;
    return (): void => URL.revokeObjectURL(url);
  }, [image]);
  return (
    <img
      ref={element}
      className={styles.originalImage}
      alt={title}
      style={{ width: `${zoom}%` }}
      onError={onError}
    />
  );
}

function WebMPreview({
  access,
  messageId,
  file,
  original,
}: {
  access: AttachmentAccess;
  messageId: string;
  file: ConversationMessageAttachment;
  original?: string;
}): ReactElement {
  const { native, conversationId } = access;
  const [source, setSource] = useState<string>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const abort = new AbortController();
    let url: string | undefined;
    const read = async (): Promise<Blob> => {
      if (native) return native.open(conversationId, messageId, file.id);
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
        url = URL.createObjectURL(blob.slice(0, blob.size, "video/webm"));
        setSource(url);
      })
      .catch(() => {
        if (!abort.signal.aborted) setFailed(true);
      });
    return () => {
      abort.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [native, conversationId, messageId, file.id, original]);
  if (failed) {
    return (
      <Text role="status" size="sm">
        {access.locale.startsWith("ko")
          ? "동영상을 재생할 수 없어요."
          : "Cannot play this video."}
      </Text>
    );
  }
  if (!source) return <Loader size="sm" />;
  return (
    <video
      className={styles.preview}
      src={source}
      aria-label={file.displayName}
      controls
      playsInline
      preload="metadata"
      onError={() => setFailed(true)}
      onTouchStart={(event) => event.stopPropagation()}
      onTouchEnd={(event) => event.stopPropagation()}
    />
  );
}

function FileDetail({
  file,
  position,
  count,
  owner,
  access,
  locale,
  move,
  onOpenImage,
}: {
  file: ConversationMessageAttachment;
  position: number;
  count: number;
  owner: AttachmentOwner;
  access: AttachmentAccess;
  locale: string;
  move: (offset: number) => void;
  onOpenImage: (image: Blob) => void;
}): ReactElement {
  const ko = locale.startsWith("ko");
  const nativePreview = useNativePreview(access, owner, file);
  const { native, address, conversationId, power } = access;
  const attachmentId = file.id;
  const messageId = "messageId" in owner ? owner.messageId : undefined;
  const nativeOriginal = Boolean(native && messageId);
  const preview = file.hasSavedPreview
    ? (nativePreview.url ??
      address?.(conversationId, owner, attachmentId, "preview"))
    : undefined;
  const original = messageId
    ? address?.(conversationId, owner, attachmentId, "original")
    : undefined;
  const scopeKey = JSON.stringify([
    conversationId,
    messageId,
    attachmentId,
    original,
  ]);
  const swipe = useRef<{ x: number; y: number } | null>(null);
  const suppressClick = useRef(false);
  const heading = useRef<HTMLDivElement>(null);
  useEffect(() => {
    heading.current?.focus({ preventScroll: true });
  }, []);
  const [probe, setProbe] = useState<{
    url: string;
    result: OriginalResult;
    bytes?: number;
  }>();
  const [actionPending, setActionPending] = useState(false);
  const [actionError, setActionError] = useState<{
    scope: string;
    action: "open" | "save";
  }>();
  const [failedPreview, setFailedPreview] = useState<string>();
  const [previewFailure, setPreviewFailure] = useState<{
    url: string;
    kind: "missing" | "unavailable";
  }>();
  useEffect(() => {
    if (native || !preview || failedPreview !== preview) {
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
  }, [native, preview, failedPreview]);
  useEffect(() => {
    if ((!original && !nativeOriginal) || power !== "running") {
      return;
    }
    const abort = new AbortController();
    const check = async (): Promise<void> => {
      try {
        if (native && messageId) {
          const verified = await native.probe(
            conversationId,
            messageId,
            attachmentId,
          );
          if (!abort.signal.aborted) {
            setProbe({ url: scopeKey, ...verified });
          }
          return;
        }
        if (!original) return;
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
            url: scopeKey,
            result,
            bytes: response.ok && Number.isSafeInteger(bytes) ? bytes : void 0,
          });
        }
      } catch {
        if (!abort.signal.aborted) {
          setProbe({ url: scopeKey, result: "unavailable" });
        }
      }
    };
    void check();
    return () => abort.abort();
  }, [
    original,
    native,
    nativeOriginal,
    power,
    messageId,
    conversationId,
    attachmentId,
    scopeKey,
  ]);
  const observed =
    power === "running" && probe?.url === scopeKey ? probe : undefined;
  const result = observed?.result;
  const image =
    result === "image" ||
    file.hasSavedPreview ||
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
  const inlineOriginal =
    (original || nativeOriginal) && result === "image" && thumbnail;
  const nativeAction = async (action: "open" | "save"): Promise<void> => {
    if (!native || !messageId || actionPending) return;
    setActionError(undefined);
    setActionPending(true);
    try {
      if (action === "open") {
        onOpenImage(await native.open(conversationId, messageId, attachmentId));
      } else {
        await native.save(conversationId, messageId, attachmentId);
      }
    } catch {
      const refreshed = await native
        .probe(conversationId, messageId, attachmentId)
        .catch(() => undefined);
      if (refreshed) {
        setProbe({ url: scopeKey, ...refreshed });
      }
      if (
        refreshed?.result !== "missing" &&
        refreshed?.result !== "unavailable"
      ) {
        setActionError({ scope: scopeKey, action });
      }
    } finally {
      setActionPending(false);
    }
  };
  const notice =
    !original && !nativeOriginal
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
    ? !native &&
      preview &&
      failedPreview === preview &&
      previewFailure?.url !== preview
      ? ko
        ? "미리보기를 확인하는 중이에요"
        : "Checking the saved preview"
      : (previewFailure?.url === preview &&
            previewFailure?.kind === "unavailable") ||
          nativePreview.error === "unavailable" ||
          (native && preview && failedPreview === preview)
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
          {result === "ready" &&
          messageId &&
          observed?.bytes !== undefined &&
          observed.bytes <= maxVideoBytes &&
          /\.webm$/i.test(file.displayName) ? (
            <WebMPreview
              key={scopeKey}
              access={access}
              file={file}
              messageId={messageId}
              original={original}
            />
          ) : inlineOriginal && nativeOriginal ? (
            <button
              type="button"
              className={styles.previewLink}
              aria-label={openLabel}
              disabled={actionPending}
              onPointerDown={(event) => {
                if (event.pointerType !== "touch")
                  suppressClick.current = false;
              }}
              onClick={(event) => {
                if (!suppressClick.current || event.detail === 0)
                  void nativeAction("open");
                suppressClick.current = false;
              }}
            >
              {thumbnail}
              <span className={styles.expand}>
                <FileIcon name="external" />
              </span>
            </button>
          ) : inlineOriginal ? (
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
      {actionError?.scope === scopeKey && (
        <div className={styles.feedback} role="alert">
          <FileIcon name="warning" />
          <strong>
            {actionError.action === "open"
              ? ko
                ? "원본을 열 수 없습니다. 다시 시도하세요."
                : "Could not open the original. Try again."
              : ko
                ? "파일을 저장할 수 없습니다. 다른 위치를 선택해 보세요."
                : "Could not save the file. Try another location."}
          </strong>
        </div>
      )}
      {(original || nativeOriginal) &&
      !inlineOriginal &&
      result !== "missing" ? (
        <div className={styles.actions}>
          {nativeOriginal && (result === "image" || result === "ready") ? (
            <Button
              loading={actionPending}
              onClick={() =>
                void nativeAction(result === "image" ? "open" : "save")
              }
              leftSection={
                <FileIcon name={result === "image" ? "external" : "download"} />
              }
            >
              {actionLabel}
            </Button>
          ) : result === "image" || result === "ready" ? (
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
