import { useClipboard } from "@mantine/hooks";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
const official = "https://relay.chapchoo.com";
export interface Code {
  id: string;
  url: string;
  width: number;
  bits: boolean[];
  expires: number;
}
interface RemoteView {
  address: string;
  configured: boolean;
  enabled: boolean;
  expires: number | null;
  devices: [string, string][];
  invitation: Code | null;
  comparison: [string, string] | null;
}
type Action =
  | { action: "read" | "reconnect" }
  | { action: "pair"; address: string }
  | { action: "allow" | "cancel" | "remove"; id: string }
  | { action: "enable"; enabled: boolean };

export interface PairingLinkProps {
  url: string;
  copied: boolean;
  failed: boolean;
  copy: () => void;
}

export function usePairingLinkContainer({
  url,
}: {
  url: string;
}): PairingLinkProps {
  const clipboard = useClipboard();
  return {
    url,
    copied: clipboard.copied,
    failed: !!clipboard.error,
    copy: () => clipboard.copy(url),
  };
}

export interface PairedDevicesProps {
  view: RemoteView | undefined;
  busy: boolean;
  failure: boolean;
  open: boolean;
  relay: string;
  official: string;
  available: boolean;
  accessValid: boolean;
  remove: [string, string] | undefined;
  setAddress: (address: string) => void;
  setRemove: (device: [string, string] | undefined) => void;
  showPairing: () => void;
  pair: () => void;
  cancel: () => void;
  run: (request: Action) => Promise<void>;
  read: () => Promise<void>;
}

export function usePairedDevicesContainer(): PairedDevicesProps {
  const [view, setView] = useState<RemoteView>();
  const [address, setAddress] = useState<string>();
  const [failure, setFailure] = useState(false);
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState(false);
  const [remove, setRemove] = useState<[string, string]>();
  const revision = useRef(0);
  const pending = useRef(false);
  const changed = useRef(false);
  const read = useCallback(async (): Promise<void> => {
    if (pending.current) {
      changed.current = true;
      return;
    }
    const id = ++revision.current;
    try {
      const value = await invoke<RemoteView>("desktop_remote", {
        request: { action: "read" },
      });
      if (id === revision.current) {
        setView(value);
        setFailure(false);
      }
    } catch {
      if (id === revision.current) setFailure(true);
    }
  }, []);
  useEffect(() => {
    let active = true;
    const refresh = (): void => {
      if (active) void read();
    };
    const events = listen("remote-state", refresh);
    void events.then(refresh, refresh);
    window.addEventListener("focus", refresh);
    return (): void => {
      active = false;
      window.removeEventListener("focus", refresh);
      void events.then((stop) => stop()).catch(() => undefined);
    };
  }, [read]);
  async function run(request: Action): Promise<void> {
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    setFailure(false);
    const id = ++revision.current;
    try {
      const next = await invoke<RemoteView>("desktop_remote", { request });
      if (id !== revision.current) return;
      setView(next);
      setAddress(undefined);
      if (request.action === "pair") setOpen(true);
      if (request.action === "allow" || request.action === "cancel")
        setOpen(false);
      if (request.action === "remove") setRemove(undefined);
    } catch {
      if (id === revision.current) setFailure(true);
    } finally {
      pending.current = false;
      setBusy(false);
      if (changed.current) {
        changed.current = false;
        void read();
      }
    }
  }
  const code = view?.invitation;

  const relay = address ?? view?.address ?? official;
  const available = relay !== official || view?.configured === true;
  const pair = (): void => {
    void run({ action: "pair", address: relay });
  };
  const cancel = (): void => {
    if (busy) return;
    if (code) void run({ action: "cancel", id: code.id });
    else setOpen(false);
  };

  return {
    view,
    busy,
    failure,
    open,
    relay,
    official,
    available,
    remove,
    accessValid: !!view?.expires && view.expires * 1000 > Date.now(),
    setAddress,
    setRemove,
    pair,
    cancel,
    run,
    read,
    showPairing: (): void => {
      if (code) setOpen(true);
      else pair();
    },
  };
}
