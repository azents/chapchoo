"use client";

import { clearChatAttemptAccount } from "@chapchoo/chat/containers/useChatSubmissions";
import { AuthenticationContext } from "@chapchoo/web-core/auth-context";
import { useWindowEvent } from "@mantine/hooks";
import { useEffect } from "react";
import { trpc } from "@/shared/rpc/client";
import type {
  IdentityState,
  InitialIdentity,
} from "@chapchoo/web-core/auth-context";
import type { ReactNode } from "react";

export function AuthProvider({
  initial,
  navigation,
  children,
}: {
  initial: InitialIdentity;
  navigation: {
    signedOut: () => void;
    authenticated: () => void;
    clearIdentity: () => void;
    logout: () => void;
  };
  children: ReactNode;
}): ReactNode {
  const utils = trpc.useUtils();
  useWindowEvent("focus", () => {
    if (initial.type === "LOADED") {
      void utils.auth.identity.invalidate();
    }
  });
  const identity = trpc.auth.identity.useQuery(void 0, {
    enabled: initial.type === "LOADED",
    ...(initial.type === "LOADED" ? { initialData: initial.data } : {}),
    retry: false,
    refetchOnMount: false,
    refetchOnReconnect: true,
    refetchOnWindowFocus: true,
  });
  useEffect(() => {
    if (
      initial.type === "LOADED" &&
      identity.data &&
      identity.data.id !== initial.data?.id
    ) {
      navigation.authenticated();
    }
  }, [initial, identity.data, navigation]);
  let state: IdentityState;
  if (identity.isError) {
    state = { type: "ERROR", reason: identity.error.data?.reason ?? null };
  } else if (identity.data) {
    state = { type: "AUTHENTICATED", user: identity.data };
  } else if (identity.data === null || initial.type === "LOADED") {
    state = { type: "SIGNED_OUT" };
  } else {
    state = { type: "ERROR", reason: initial.reason };
  }
  const clearAttempts = (): Promise<void> => {
    const accountId =
      identity.data?.id ??
      (initial.type === "LOADED" ? initial.data?.id : void 0);
    return accountId
      ? clearChatAttemptAccount(accountId).catch(() => {})
      : Promise.resolve();
  };
  return (
    <AuthenticationContext.Provider
      value={{
        state,
        checking: identity.isFetching,
        logout: () => {
          void clearAttempts().finally(navigation.logout);
        },
        recheck: async () => {
          const user = await utils.auth.identity.fetch();
          if (user === null) {
            await clearAttempts();
            navigation.signedOut();
          }
        },
        authenticated: navigation.authenticated,
        clearIdentity: () => {
          void clearAttempts().finally(navigation.clearIdentity);
        },
      }}
    >
      {children}
    </AuthenticationContext.Provider>
  );
}
