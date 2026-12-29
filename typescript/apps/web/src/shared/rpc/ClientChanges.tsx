"use client";
import { ChangeProvider, useChanges } from "@chapchoo/chat/changes";
import { useAuth } from "@chapchoo/web-core/auth-context";
import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect } from "react";
import { z } from "zod";
import { readChanges } from "./changeStream";
import { trpc } from "./client";
import type { Watch } from "@chapchoo/chat/changes";
import type { ReactNode } from "react";

// TanStack invalidation during an existing fetch may reuse that very response.
// Drain at most one follow-up per active query. Inactive data is only marked stale.
function QueryChanges(): null {
  const queries = useQueryClient();
  const changes = useChanges();
  useEffect(() => {
    if (!changes) {
      return;
    }
    const busy = new Set<string>();
    const dirty = new Set<string>();
    let active = true;
    const unsubscribe = changes.observe((change) => {
      const all = change.scope === "account" || change.scope === "ready";
      for (const query of queries.getQueryCache().getAll()) {
        const [path, options] = query.queryKey;
        const parts = z.array(z.string()).safeParse(path);
        if (!parts.success) {
          continue;
        }
        const [area = "", name = ""] = parts.data;
        if (area === "conversations") {
          if (
            !["model", "systemPrompt", "supply", "notificationState"].includes(
              name,
            )
          ) {
            continue;
          }
        } else if (area === "computers") {
          if (change.scope === "chat") {
            continue;
          }
          if (name === "providers" && !all && change.scope !== "catalog") {
            continue;
          }
        } else if (
          !all ||
          !["teams", "authentications", "invitations"].includes(area)
        ) {
          continue;
        }
        const input = z
          .object({ input: z.object({ agentId: z.string() }) })
          .safeParse(options);
        if (
          input.success &&
          change.agentIds.length &&
          !change.agentIds.includes(input.data.input.agentId)
        ) {
          continue;
        }
        const key = query.queryHash;
        query.invalidate();
        if (!query.isActive()) {
          continue;
        }
        if (busy.has(key)) {
          dirty.add(key);
          continue;
        }
        busy.add(key);
        const drain = async (): Promise<void> => {
          try {
            do {
              dirty.delete(key);
              if (query.state.fetchStatus === "fetching") {
                await query.promise?.catch(() => void 0);
              }
              if (
                !active ||
                !query.isActive() ||
                queries.getQueryCache().get(key) !== query
              ) {
                break;
              }
              await queries.refetchQueries(
                { predicate: (item) => item === query, type: "active" },
                { cancelRefetch: false },
              );
            } while (dirty.has(key));
          } finally {
            busy.delete(key);
            dirty.delete(key);
          }
        };
        void drain();
      }
    });
    return () => {
      active = false;
      unsubscribe();
    };
  }, [changes, queries]);
  return null;
}

export function ClientChanges({
  basePath,
  children,
}: {
  basePath: string;
  children: ReactNode;
}): ReactNode {
  const auth = useAuth();
  const account =
    auth.state.type === "AUTHENTICATED" ? auth.state.user.id : null;
  const utils = trpc.useUtils();
  const watch = useCallback<Watch>(
    async (signal, accept) => {
      if (!account) {
        return;
      }
      const response = await fetch(`${basePath}/api/client/changes`, {
        method: "POST",
        credentials: "same-origin",
        mode: "same-origin",
        redirect: "error",
        cache: "no-store",
        signal,
        headers: { "X-Chapchoo-Account": account },
      });
      if (signal.aborted) {
        return;
      }
      if (response.status === 401 || response.status === 409) {
        await utils.auth.identity.invalidate();
        return;
      }
      await readChanges(response, accept);
    },
    [account, basePath, utils],
  );
  if (!account) {
    return children;
  }
  return (
    <ChangeProvider key={account} watch={watch}>
      <QueryChanges />
      {children}
    </ChangeProvider>
  );
}
