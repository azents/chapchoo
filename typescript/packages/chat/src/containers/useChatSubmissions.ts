"use client";
import { InputAttemptDisposition } from "@chapchoo/rpc-client/wire/conversations";
import { useEffect, useRef, useState } from "react";
import type {
  InputAttemptKey,
  InputReceipt,
} from "@chapchoo/web-core/conversation-types";
import type {
  ChatSubmission,
  ConversationControls,
  MessageControls,
} from "../types";

export class ChatSubmissionRejected extends Error {}

export function inputAttemptClosed(
  disposition: InputAttemptDisposition,
): boolean {
  return (
    disposition === InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_CLOSED ||
    disposition === InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_DELIVERED
  );
}

export interface ChatAttempt extends InputAttemptKey {
  text: string;
  files: File[];
  expiresAt: number;
  bubbleId: string;
  uploadIds?: string[];
  parent?: InputAttemptKey;
}

interface OutboxEntry {
  key: string;
  scope: string;
  attempt: ChatAttempt;
  failure?: boolean;
  removeRequested?: boolean;
}

type ProtectionKey = () => Promise<CryptoKey>;

interface SealedPayload {
  text: ArrayBuffer;
  files: ArrayBuffer[];
}

interface StoredAttempt extends OutboxEntry {
  sealed?: SealedPayload;
  bytes?: number;
}

function payloadBytes(attempt: ChatAttempt): number {
  return (
    new TextEncoder().encode(attempt.text).length +
    attempt.files.reduce((size, file) => size + file.size, 0)
  );
}

async function sealBytes(
  key: CryptoKey,
  identity: string,
  bytes: ArrayBuffer,
): Promise<ArrayBuffer> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ciphertext = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv, additionalData: new TextEncoder().encode(identity) },
    key,
    bytes,
  );
  const stored = new Uint8Array(iv.length + ciphertext.byteLength);
  stored.set(iv);
  stored.set(new Uint8Array(ciphertext), iv.length);
  return stored.buffer;
}

function openBytes(
  key: CryptoKey,
  identity: string,
  value: ArrayBuffer,
): Promise<ArrayBuffer> {
  return crypto.subtle.decrypt(
    {
      name: "AES-GCM",
      iv: value.slice(0, 12),
      additionalData: new TextEncoder().encode(identity),
    },
    key,
    value.slice(12),
  );
}

async function protect(
  entry: OutboxEntry,
  loadKey: ProtectionKey,
): Promise<StoredAttempt> {
  const key = await loadKey();
  const { text, files, ...metadata } = entry.attempt;
  const body = new TextEncoder().encode(
    JSON.stringify({
      text,
      files: files.map(({ name, type, lastModified }) => ({
        name,
        type,
        lastModified,
      })),
    }),
  );
  const sealed: SealedPayload = {
    text: await sealBytes(key, entry.key, body.buffer),
    files: [],
  };
  for (const [index, file] of files.entries()) {
    sealed.files.push(
      await sealBytes(
        key,
        JSON.stringify([entry.key, index]),
        await file.arrayBuffer(),
      ),
    );
  }
  return {
    ...entry,
    attempt: { ...metadata, text: "", files: [] },
    sealed,
    bytes: payloadBytes(entry.attempt),
  };
}

async function reveal(
  entry: StoredAttempt,
  loadKey?: ProtectionKey,
): Promise<OutboxEntry> {
  if (!entry.sealed) return entry;
  if (!loadKey) throw new Error("Chat recovery key is unavailable");
  const key = await loadKey();
  const body = new TextDecoder().decode(
    await openBytes(key, entry.key, entry.sealed.text),
  );
  const payload = JSON.parse(body) as {
    text: string;
    files: Array<{ name: string; type: string; lastModified: number }>;
  };
  const files: File[] = [];
  for (const [index, part] of entry.sealed.files.entries()) {
    const file = payload.files[index];
    if (!file) throw new Error("Invalid Chat recovery payload");
    const bytes = await openBytes(
      key,
      JSON.stringify([entry.key, index]),
      part,
    );
    files.push(new File([bytes], file.name, file));
  }
  return { ...entry, attempt: { ...entry.attempt, text: payload.text, files } };
}

interface VisibleAttempt extends OutboxEntry {
  receipt?: InputReceipt;
  removing?: boolean;
  storageFailed?: boolean;
}

const scopeOwners = new Map<string, AbortController>();

function scopeOwner(scope: string): AbortController {
  let owner = scopeOwners.get(scope);
  if (!owner) {
    owner = new AbortController();
    scopeOwners.set(scope, owner);
  }
  return owner;
}

function revokeScopes(matches: (scope: string) => boolean): void {
  for (const [scope, owner] of scopeOwners) {
    if (matches(scope)) {
      owner.abort();
      scopeOwners.delete(scope);
    }
  }
}

const attemptLimit = 32;
const byteLimit = 256 * 1024 * 1024;

function database(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("chapchoo-chat-attempts", 1);
    request.onupgradeneeded = () => {
      request.result
        .createObjectStore("attempts", { keyPath: "key" })
        .createIndex("scope", "scope");
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () =>
      reject(
        new Error("Chat recovery database is unavailable", {
          cause: request.error,
        }),
      );
  });
}

async function transaction<T>(
  mode: IDBTransactionMode,
  action: (store: IDBObjectStore, setResult: (value: T) => void) => void,
): Promise<T> {
  const db = await database();
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction("attempts", mode);
      let result: T;
      tx.oncomplete = () => resolve(result);
      tx.onabort = () =>
        reject(
          new Error("Chat recovery storage was unavailable", {
            cause: tx.error,
          }),
        );
      tx.onerror = () =>
        reject(
          new Error("Chat recovery transaction failed", { cause: tx.error }),
        );
      action(tx.objectStore("attempts"), (value) => {
        result = value;
      });
    });
  } finally {
    db.close();
  }
}

async function read(
  scope: string,
  loadKey?: ProtectionKey,
): Promise<OutboxEntry[]> {
  const stored = await transaction<StoredAttempt[]>(
    "readonly",
    (store, done) => {
      const request = store.index("scope").getAll(scope);
      request.onsuccess = () => done(request.result as StoredAttempt[]);
    },
  );
  const decoded = await Promise.allSettled(
    stored.map((entry) => reveal(entry, loadKey)),
  );
  return decoded.flatMap((result) =>
    result.status === "fulfilled" ? [result.value] : [],
  );
}

type OutboxUpdate = "create" | "stage" | "fail" | "remove";

async function save(
  entry: OutboxEntry,
  authority: AbortSignal,
  operation: OutboxUpdate,
  loadKey?: ProtectionKey,
): Promise<OutboxEntry | undefined> {
  const incoming =
    operation === "create" && loadKey ? await protect(entry, loadKey) : entry;
  return transaction("readwrite", (store, done) => {
    const request = store.index("scope").getAll(entry.scope);
    request.onsuccess = () => {
      if (authority.aborted) {
        store.transaction.abort();
        return;
      }
      const entries = request.result as StoredAttempt[];
      const previous = entries.find((item) => item.key === entry.key);
      if (operation === "create" ? previous : !previous) {
        done(undefined);
        return;
      }
      const next: StoredAttempt = previous
        ? {
            ...previous,
            attempt:
              operation === "stage"
                ? {
                    ...entry.attempt,
                    text: previous.attempt.text,
                    files: previous.attempt.files,
                  }
                : previous.attempt,
            failure:
              previous.failure ||
              operation === "fail" ||
              operation === "remove",
            removeRequested: previous.removeRequested || operation === "remove",
          }
        : incoming;
      const bytes = [
        ...entries.filter((item) => item.key !== entry.key),
        next,
      ].reduce(
        (size, item) => size + (item.bytes ?? payloadBytes(item.attempt)),
        0,
      );
      if ((!previous && entries.length >= attemptLimit) || bytes > byteLimit) {
        store.transaction.abort();
        return;
      }
      store.put(next);
      done({
        key: next.key,
        scope: next.scope,
        failure: next.failure,
        removeRequested: next.removeRequested,
        attempt: {
          ...next.attempt,
          text: entry.attempt.text,
          files: entry.attempt.files,
        },
      });
    };
  });
}

function discard(key: string, closed = false): Promise<boolean> {
  return transaction("readwrite", (store, done) => {
    const request = store.get(key);
    request.onsuccess = () => {
      const previous = request.result as StoredAttempt | undefined;
      if (!closed && previous?.removeRequested) {
        done(false);
        return;
      }
      store.delete(key);
      done(true);
    };
  });
}

function supersedes(entry: OutboxEntry, previous: OutboxEntry): boolean {
  return (
    previous.scope === entry.scope &&
    previous.key !== entry.key &&
    previous.attempt.bubbleId === entry.attempt.bubbleId &&
    previous.attempt.expiresAt <= entry.attempt.expiresAt
  );
}

function discardSuperseded(entry: OutboxEntry): Promise<void> {
  return transaction("readwrite", (store, done) => {
    const request = store.index("scope").getAll(entry.scope);
    request.onsuccess = () => {
      const entries = request.result as StoredAttempt[];
      for (const previous of entries) {
        if (supersedes(entry, previous)) store.delete(previous.key);
      }
      done(void 0);
    };
  });
}

export function clearChatAttemptScope(scope: string): Promise<void> {
  revokeScopes((value) => scope === value);
  return transaction("readwrite", (store, done) => {
    const request = store.index("scope").openKeyCursor(scope);
    request.onsuccess = () => {
      const cursor = request.result;
      if (!cursor) {
        done(void 0);
        return;
      }
      store.delete(cursor.primaryKey);
      cursor.continue();
    };
  });
}

function scopeAccount(scope: string): string | undefined {
  const [account] = JSON.parse(scope) as [unknown, ...unknown[]];
  return typeof account === "string" ? account : undefined;
}

function clearChatAttempts(matcher: (scope: string) => boolean): Promise<void> {
  revokeScopes(matcher);
  return transaction("readwrite", (store, done) => {
    const request = store.openCursor();
    request.onsuccess = () => {
      const cursor = request.result;
      if (!cursor) {
        done(void 0);
        return;
      }
      const entry = cursor.value as OutboxEntry;
      if (matcher(entry.scope)) cursor.delete();
      cursor.continue();
    };
  });
}

export function clearChatAttemptContext(context: string): Promise<void> {
  return clearChatAttempts((scope) => {
    const account = scopeAccount(scope);
    return (
      account === context ||
      account?.startsWith(context.slice(0, -1) + ",") === true
    );
  });
}

export function clearChatAttemptAccount(accountId: string): Promise<void> {
  return clearChatAttempts((scope) => scopeAccount(scope) === accountId);
}

async function beforeDeadline<T>(
  task: Promise<T>,
  expiresAt: number,
): Promise<T> {
  let timer: number | undefined;
  try {
    return await Promise.race([
      task,
      new Promise<never>((_, reject) => {
        timer = window.setTimeout(
          () => reject(new Error("Chat acceptance observation expired")),
          Math.max(0, expiresAt - Date.now()),
        );
      }),
    ]);
  } finally {
    window.clearTimeout(timer);
  }
}

interface AttemptResult {
  disposition: InputAttemptDisposition;
  acceptance?: InputReceipt;
}

interface AttemptConnection {
  scope: string;
  authorized: boolean;
  connected: boolean;
  protectionKey?: ProtectionKey;
  readAttempt: (key: InputAttemptKey) => Promise<AttemptResult>;
  closeAttempt: (key: InputAttemptKey) => Promise<AttemptResult>;
  closed(key: InputAttemptKey): void;
  refresh(): void;
}

export function useChatSubmissions(
  options: AttemptConnection,
  { header, inputs }: ConversationControls["region"],
  { messages }: MessageControls["region"],
): {
  submissions: ChatSubmission[];
  submit: (
    attempt: ChatAttempt,
    send: (
      frozen: ChatAttempt,
      update: (next: ChatAttempt) => Promise<void>,
      requireLive: () => void,
      signal: AbortSignal,
    ) => Promise<InputReceipt>,
  ) => Promise<void>;
  remove: (attempt: ChatAttempt) => void;
} {
  const [pending, setPending] = useState<VisibleAttempt[]>([]);
  const handlers = useRef(options);
  handlers.current = options;
  const running = useRef(new Set<string>());
  const activeBubbles = useRef(new Set<string>());
  const closing = useRef(new Set<string>());
  const authority = scopeOwner(options.scope);
  const owns = (scope: string): boolean =>
    !authority.signal.aborted &&
    handlers.current.authorized &&
    handlers.current.scope === scope;

  function update(entry: VisibleAttempt): void {
    if (!owns(entry.scope)) return;
    setPending((items) => [
      ...items.filter((item) => item.key !== entry.key),
      entry,
    ]);
  }
  function removeVisible(key: string): void {
    setPending((items) => items.filter((item) => item.key !== key));
  }
  function showFailure(entry: OutboxEntry): void {
    if (!owns(entry.scope)) return;
    setPending((items) =>
      items.map((item) =>
        item.key === entry.key
          ? {
              ...item,
              failure: true,
              removeRequested: item.removeRequested || entry.removeRequested,
            }
          : item,
      ),
    );
  }
  function settleClosed(entry: OutboxEntry, receipt?: InputReceipt): void {
    if (!owns(entry.scope)) return;
    handlers.current.closed({
      ...entry.attempt,
      conversationId: receipt?.conversationId ?? entry.attempt.conversationId,
      operationId: receipt?.id ?? entry.attempt.operationId,
    });
  }
  async function releaseParent(entry: OutboxEntry): Promise<void> {
    if (!entry.attempt.parent || !owns(entry.scope)) return;
    await discardSuperseded(entry).catch(() => {});
    setPending((items) => items.filter((item) => !supersedes(entry, item)));
  }
  async function accepted(
    entry: OutboxEntry,
    receipt: InputReceipt,
  ): Promise<void> {
    if (
      receipt.requestId !== entry.attempt.requestId ||
      !receipt.conversationId ||
      !receipt.id
    ) {
      throw new Error("Unexpected Chat acceptance");
    }
    if (!owns(entry.scope)) return;
    update({ ...entry, receipt, failure: false });
    await releaseParent(entry);
    await discard(entry.key).catch(() => {});
    if (owns(entry.scope)) handlers.current.refresh();
  }
  async function observe(entry: OutboxEntry): Promise<void> {
    if (Date.now() >= entry.attempt.expiresAt) showFailure(entry);
    do {
      if (!owns(entry.scope)) return;
      if (handlers.current.connected) {
        try {
          const now = Date.now();
          const status = await beforeDeadline(
            handlers.current.readAttempt(entry.attempt),
            now >= entry.attempt.expiresAt
              ? now + 1000
              : entry.attempt.expiresAt,
          );
          if (!owns(entry.scope)) return;
          if (
            status.disposition ===
              InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_CLOSED ||
            status.disposition ===
              InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_DELIVERED
          ) {
            if (status.acceptance?.requestId === entry.attempt.requestId) {
              await releaseParent(entry);
            }
            settleClosed(entry, status.acceptance);
            await discard(entry.key, true);
            removeVisible(entry.key);
            if (owns(entry.scope)) handlers.current.refresh();
            return;
          }
          if (status.acceptance) {
            await accepted(entry, status.acceptance);
            return;
          }
        } catch {
          // The original observation deadline still applies.
        }
      }
      const remaining = entry.attempt.expiresAt - Date.now();
      if (remaining <= 0) break;
      await new Promise<void>((resolve) =>
        window.setTimeout(resolve, Math.min(1000, remaining)),
      );
    } while (true);
    if (!owns(entry.scope)) return;
    showFailure(entry);
    void save(entry, authority.signal, "fail").then(
      (saved) => {
        if (saved?.removeRequested) showFailure(saved);
      },
      () => {},
    );
  }
  async function close(entry: OutboxEntry): Promise<void> {
    if (!owns(entry.scope) || closing.current.has(entry.key)) return;
    closing.current.add(entry.key);
    try {
      const removed = await save(entry, authority.signal, "remove");
      if (!removed) return;
      update({ ...removed, removing: true });
      if (!owns(entry.scope) || !handlers.current.connected) return;
      const status = await handlers.current.closeAttempt(removed.attempt);
      if (!owns(entry.scope)) return;
      if (
        status.disposition ===
          InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_CLOSED ||
        status.disposition ===
          InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_DELIVERED
      ) {
        const parent = removed.attempt.parent;
        if (!status.acceptance && parent) {
          const previous = await handlers.current.closeAttempt(parent);
          if (
            previous.disposition !==
              InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_CLOSED &&
            previous.disposition !==
              InputAttemptDisposition.INPUT_ATTEMPT_DISPOSITION_DELIVERED
          )
            return;
        }
        await releaseParent(removed);
        settleClosed(removed, status.acceptance);
        await discard(entry.key, true);
        removeVisible(entry.key);
        if (owns(entry.scope)) handlers.current.refresh();
      }
    } catch {
      // Preserve the exact removal intent through reconnection.
    } finally {
      setPending((items) =>
        items.map((item) =>
          item.key === entry.key ? { ...item, removing: false } : item,
        ),
      );
      closing.current.delete(entry.key);
    }
  }

  const recover = useRef(() => {});
  recover.current = () => {
    const current = handlers.current;
    if (!current.authorized) {
      void clearChatAttemptScope(current.scope).catch(() => {});
      setPending((items) =>
        items.filter((item) => item.scope !== current.scope),
      );
      return;
    }
    void read(current.scope, current.protectionKey).then(
      (entries) => {
        if (!owns(current.scope)) return;
        for (const entry of entries) {
          if (running.current.has(entry.key)) continue;
          update({
            ...entry,
            failure: entry.failure || Date.now() >= entry.attempt.expiresAt,
          });
          if (entry.removeRequested) {
            if (current.connected) void close(entry);
          } else {
            running.current.add(entry.key);
            void observe(entry).finally(() =>
              running.current.delete(entry.key),
            );
          }
        }
      },
      () => {},
    );
  };
  useEffect(() => {
    recover.current();
  }, [options.scope, options.authorized, options.connected]);

  const recordedResult = (entry: VisibleAttempt): boolean => {
    const conversation =
      entry.receipt?.conversationId ?? entry.attempt.conversationId;
    const operation = entry.receipt?.id;
    return messages.some(
      (message) =>
        message.sourceInputRequestId === entry.attempt.requestId &&
        (!operation || message.sourceInputId === operation) &&
        (!conversation || conversation === header.conversationId),
    );
  };
  const retainedInput = (entry: VisibleAttempt) => {
    const conversation =
      entry.receipt?.conversationId ?? entry.attempt.conversationId;
    return inputs?.find(
      (input) =>
        input.requestId === entry.attempt.requestId &&
        (!entry.receipt || input.id === entry.receipt.id) &&
        (!conversation || input.conversationId === conversation),
    );
  };
  async function releaseConfirmed(
    delivered: boolean,
    entry: OutboxEntry,
  ): Promise<boolean> {
    await releaseParent(entry);
    return discard(entry.key, delivered);
  }
  useEffect(() => {
    for (const entry of pending) {
      if (!owns(entry.scope)) continue;
      const result = recordedResult(entry);
      if (!result && !retainedInput(entry)) continue;
      void releaseConfirmed(result, entry)
        .then((released) => {
          if (released) removeVisible(entry.key);
        })
        .catch(() => {});
    }
    // Exact retained input transfers payload ownership, except for a saved removal.
  }, [header.conversationId, inputs, messages, pending, options.scope]);
  useEffect(() => {
    if (!options.connected) return;
    void read(options.scope, options.protectionKey).then(
      (entries) => {
        for (const entry of entries) {
          if (
            entry.removeRequested &&
            retainedInput(entry)?.observation === "failed"
          ) {
            void close(entry);
          }
        }
      },
      () => {},
    );
  }, [options.connected, options.scope, inputs]);

  const visible = new Map<string, VisibleAttempt>();
  for (const entry of pending) {
    const { attempt } = entry;
    if (
      !owns(entry.scope) ||
      attempt.agentId !== header.agentId ||
      (attempt.conversationId &&
        header.conversationId &&
        attempt.conversationId !== header.conversationId) ||
      recordedResult(entry) ||
      retainedInput(entry)
    )
      continue;
    const current = visible.get(attempt.bubbleId);
    if (!current || current.attempt.expiresAt <= attempt.expiresAt) {
      visible.set(attempt.bubbleId, entry);
    }
  }

  return {
    submissions: [...visible.values()].map(
      ({ attempt, failure, removing }) => ({
        ...attempt,
        fileNames: attempt.files.map((file) => file.name),
        failure,
        removing,
        retry: attempt,
      }),
    ),
    async submit(attempt, send) {
      const scope = options.scope;
      const key = JSON.stringify([scope, attempt.requestId]);
      const bubble = JSON.stringify([scope, attempt.bubbleId]);
      let entry: OutboxEntry = { key, scope, attempt };
      if (
        !owns(scope) ||
        running.current.has(key) ||
        activeBubbles.current.has(bubble)
      )
        return;
      running.current.add(key);
      activeBubbles.current.add(bubble);
      update(entry);
      try {
        const saved = await save(
          entry,
          authority.signal,
          "create",
          options.protectionKey,
        );
        if (!saved) throw new Error("Chat attempt already exists");
        entry = saved;
      } catch {
        update({ ...entry, failure: true, storageFailed: true });
        running.current.delete(key);
        activeBubbles.current.delete(bubble);
        return;
      }
      const transport = new AbortController();
      const revokeTransport = (): void => transport.abort();
      authority.signal.addEventListener("abort", revokeTransport, {
        once: true,
      });
      try {
        const requireLive = (): void => {
          if (
            !owns(scope) ||
            transport.signal.aborted ||
            !handlers.current.connected ||
            Date.now() >= attempt.expiresAt
          ) {
            throw new Error("Chat attempt is unavailable");
          }
        };
        requireLive();
        const receipt = await beforeDeadline(
          send(
            attempt,
            async (frozen) => {
              requireLive();
              const staged = await save(
                { ...entry, attempt: frozen },
                authority.signal,
                "stage",
              );
              if (!staged || staged.removeRequested)
                throw new Error("Chat attempt is unavailable");
              entry = staged;
              requireLive();
              update(entry);
            },
            requireLive,
            transport.signal,
          ),
          attempt.expiresAt,
        ).finally(revokeTransport);
        await accepted(entry, receipt);
      } catch (error) {
        if (error instanceof ChatSubmissionRejected) {
          if (entry.attempt.parent) {
            await discard(entry.key).catch(() => {});
            removeVisible(entry.key);
          } else if (owns(entry.scope)) {
            const failed = { ...entry, failure: true };
            update(failed);
            await save(failed, authority.signal, "fail").catch(() => {});
          }
        } else {
          await observe(entry);
        }
      } finally {
        revokeTransport();
        authority.signal.removeEventListener("abort", revokeTransport);
        running.current.delete(key);
        activeBubbles.current.delete(bubble);
      }
    },
    remove(attempt) {
      const entry = pending.find(
        (value) =>
          owns(value.scope) && value.attempt.requestId === attempt.requestId,
      );
      if (entry?.storageFailed) {
        removeVisible(entry.key);
      } else if (entry) {
        void close(entry);
      }
    },
  };
}
