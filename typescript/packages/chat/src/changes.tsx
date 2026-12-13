"use client";

import {
  createContext,
  useContext,
  useEffect,
  useState,
  useSyncExternalStore,
} from "react";
import type { ReactNode } from "react";

export interface Change {
  scope: "ready" | "agent" | "chat" | "account" | "catalog";
  agentIds: readonly string[];
}

export type Watch = (
  signal: AbortSignal,
  accept: (change: Change) => void,
) => Promise<void>;

// Every attempt must start with ready. This is also the recovery barrier for
// unknown gaps and reads that began before the receiver was registered.
export class AccountChanges {
  private readonly listeners = new Set<(change: Change) => void>();
  private readonly status = new Set<() => void>();
  private live = false;
  readonly connected = (): boolean => this.live;
  readonly subscribe = (callback: () => void): (() => void) => {
    this.status.add(callback);
    return () => this.status.delete(callback);
  };
  readonly observe = (listener: (change: Change) => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };
  private setLive(next: boolean): void {
    if (this.live === next) return;
    this.live = next;
    this.status.forEach((listener) => listener());
  }
  start(watch: Watch): () => void {
    let current: AbortController | undefined;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let delay = 500;
    let disposed = false;
    const stop = (): void => {
      clearTimeout(retry);
      current?.abort();
      current = undefined;
      this.setLive(false);
    };
    const connect = (): void => {
      if (disposed || current || document.hidden || !navigator.onLine) return;
      const attempt = new AbortController();
      current = attempt;
      let ready = false;
      const accept = (change: Change): void => {
        if (attempt.signal.aborted) return;
        if ((change.scope === "ready") === ready) {
          attempt.abort();
          return;
        }
        if (!ready) {
          ready = true;
          this.setLive(true);
        }
        this.listeners.forEach((callback) => callback(change));
      };
      const started = Date.now();
      const ended = (): void => {
        if (current !== attempt) return;
        stop();
        if (ready && Date.now() - started >= 10_000) delay = 500;
        retry = setTimeout(connect, delay);
        delay = Math.min(delay * 2, 15_000);
      };
      void watch(attempt.signal, accept).then(ended, ended);
    };
    const visible = (): void => {
      if (document.hidden || !navigator.onLine) stop();
      else connect();
    };
    document.addEventListener("visibilitychange", visible);
    window.addEventListener("online", visible);
    window.addEventListener("offline", stop);
    window.addEventListener("pagehide", stop);
    window.addEventListener("pageshow", visible);
    connect();
    return () => {
      disposed = true;
      stop();
      document.removeEventListener("visibilitychange", visible);
      window.removeEventListener("online", visible);
      window.removeEventListener("offline", stop);
      window.removeEventListener("pagehide", stop);
      window.removeEventListener("pageshow", visible);
    };
  }
}

export const ChangesContext = createContext<AccountChanges | null>(null);
export function ChangeProvider({
  watch,
  children,
}: {
  watch: Watch;
  children: ReactNode;
}): ReactNode {
  const [changes] = useState(() => new AccountChanges());
  useEffect(() => changes.start(watch), [changes, watch]);
  return (
    <ChangesContext.Provider value={changes}>
      {children}
    </ChangesContext.Provider>
  );
}
export function useChanges(): AccountChanges | null {
  return useContext(ChangesContext);
}
const idle = (): boolean => false;
const noop = (): (() => void) => () => {};
export function useConnected(changes: AccountChanges | null): boolean {
  return useSyncExternalStore(
    changes?.subscribe ?? noop,
    changes?.connected ?? idle,
    idle,
  );
}
export function affects(change: Change, agentId: string): boolean {
  return !change.agentIds.length || change.agentIds.includes(agentId);
}
