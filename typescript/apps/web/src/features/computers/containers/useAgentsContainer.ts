"use client";
import { chatCopy, requestErrorLabel } from "@chapchoo/chat/copy";
import { WorkSessionLimit } from "@chapchoo/chat/WorkSessionLimit";
import { formatDisplayDate } from "@chapchoo/ui/displayFormatting";
import {
  randomAgentPalette,
  validAgentPalette,
} from "@chapchoo/web-core/agent-profile";
import { useAuth } from "@chapchoo/web-core/auth-context";
import { computerCopy } from "@chapchoo/web-core/computer-messages";
import { useDisplay } from "@chapchoo/web-core/display-context";
import { displayText } from "@chapchoo/web-core/display-messages";
import { initialQuery } from "@chapchoo/web-core/page-state";
import { agentsPath } from "@chapchoo/web-core/workspace";
import { useDocumentVisibility, useMediaQuery } from "@mantine/hooks";
import { useLocale } from "next-intl";
import { createElement, useEffect, useRef, useState } from "react";
import { useAppearanceControl } from "@/shared/appearance/useAppearanceControl";
import { AgentAuthenticationPage } from "@/shared/authentications/AgentAuthenticationPage";
import { trpc } from "@/shared/rpc/client";
import { requestCode, requestError } from "@/shared/rpc/request-error";
import { AgentToolsPage } from "../AgentToolsPage";
import { creationCopy } from "../creationCopy";
import { computerDetailCopy } from "../detailCopy";
import { SystemPromptPage } from "../SystemPromptPage";
import { useAgentTaskClient } from "./useAgentTasksContainer";
import { useComputerActions } from "./useComputerActions";
import type {
  AgentsInput,
  AgentsProps,
  InitialAgents,
  ProfileDraft,
  ProfileEditor,
} from "../types";
import type { AgentView, OwnerAction } from "@chapchoo/web-core/computer";

export function useAgentsContainer({
  initial,
  basePath,
}: AgentsInput): AgentsProps {
  const agentsHref = agentsPath(basePath, initial.teamHandle);
  const auth = useAuth();
  const mobile = useMediaQuery("(max-width: 48em)");
  const visibility = useDocumentVisibility();
  const enabled =
    visibility === "visible" && auth.state.type === "AUTHENTICATED";
  const locale = useLocale();
  const copy = computerCopy(locale);
  const profileCopy = creationCopy(locale);
  const detailCopy = computerDetailCopy(locale);
  const workClient = useAgentTaskClient().work;
  const [detailsOpened, setDetailsOpened] = useState(false);
  const { value: display } = useDisplay();
  const appearance = useAppearanceControl();
  const utils = trpc.useUtils();
  const [editor, setEditor] = useState<ProfileEditor>({ type: "closed" });
  const [imageAfter, setImageAfter] = useState<string | null>(null);
  const saving = useRef(false);
  const editBase = useRef<AgentView | null>(null);
  const images = trpc.computers.images.useQuery(
    imageAfter ? { after: imageAfter } : {},
    {
      enabled: enabled && editor.type !== "closed",
      retry: false,
    },
  );
  const updateProfile = trpc.computers.updateProfile.useMutation({
    retry: false,
  });
  const [submission, setSubmission] = useState<
    | { type: "ready" }
    | { type: "pending" }
    | { type: "error"; action: OwnerAction | "force"; message: string }
  >({ type: "ready" });
  const busy = useRef(false);
  const listInput = {
    teamId: initial.teamId,
    ...(initial.type === "list" && initial.after
      ? { after: initial.after }
      : {}),
  };
  const list = trpc.computers.list.useQuery(listInput, {
    ...(initial.type === "list"
      ? initialQuery(initial.page, initial.renderedAt)
      : {}),
    enabled: enabled && initial.type === "list",
    retry: false,
    refetchOnWindowFocus: true,
  });
  const agentId = initial.type === "detail" ? initial.agent.id : "";
  const detail = trpc.computers.get.useQuery(
    { agentId },
    {
      ...(initial.type === "detail"
        ? initialQuery(initial.agent, initial.renderedAt)
        : {}),
      enabled: enabled && initial.type === "detail",
      retry: false,
      refetchOnWindowFocus: true,
    },
  );
  const lifecycle = trpc.computers.lifecycle.useMutation({ retry: false });
  const force = trpc.computers.forceRemove.useMutation({ retry: false });
  const data: InitialAgents =
    initial.type === "list"
      ? { ...initial, page: list.data ?? initial.page }
      : { ...initial, agent: detail.data ?? initial.agent };
  function editDraft(patch: Partial<ProfileDraft>): void {
    if (saving.current) {
      return;
    }
    setEditor((current) =>
      current.type === "editing"
        ? {
            type: "editing",
            draft: { ...current.draft, ...patch },
            error: null,
          }
        : current,
    );
  }
  async function saveProfile(): Promise<void> {
    if (
      saving.current ||
      editor.type !== "editing" ||
      !editor.draft.name.trim()
    ) {
      return;
    }
    const expected = editBase.current;
    if (!expected) {
      return;
    }
    saving.current = true;
    const draft = editor.draft;
    setEditor({ type: "saving", draft });
    try {
      const saved = await updateProfile.mutateAsync({
        agentId,
        name: draft.name.trim(),
        profileImageId: draft.image.id,
        paletteKey: draft.paletteKey,
        expected: {
          name: expected.name,
          profileImageId: expected.profileImage.id,
          paletteKey: expected.paletteKey,
        },
      });
      utils.computers.get.setData({ agentId }, saved);
      setEditor({ type: "closed" });
      void utils.computers.invalidate();
    } catch (failure) {
      const updated =
        requestCode(failure) === "CONFLICT"
          ? await utils.computers.get
              .fetch({ agentId }, { staleTime: 0 })
              .catch(() => null)
          : null;
      if (updated) {
        editBase.current = updated;
      }
      setEditor({
        type: "editing",
        draft: updated
          ? {
              name: draft.name === expected.name ? updated.name : draft.name,
              image:
                draft.image.id === expected.profileImage.id
                  ? updated.profileImage
                  : draft.image,
              paletteKey:
                draft.paletteKey === expected.paletteKey
                  ? updated.paletteKey
                  : draft.paletteKey,
            }
          : draft,
        error: updated ? profileCopy.profileChanged : profileCopy.saveFailed,
      });
    } finally {
      saving.current = false;
    }
  }
  const failure = (initial.type === "list" ? list : detail).error?.data;
  const revoked =
    failure?.code === "NOT_FOUND" ||
    failure?.code === "FORBIDDEN" ||
    failure?.reason === "DOMAIN_REASON_NOT_FOUND" ||
    failure?.reason === "DOMAIN_REASON_PERMISSION_DENIED";
  useEffect(() => {
    if (revoked) {
      window.location.replace(
        initial.type === "list" ? `${basePath}/` : agentsHref,
      );
    }
  }, [revoked, initial.type, basePath, agentsHref]);
  async function refresh(): Promise<void> {
    await utils.computers.invalidate();
  }
  async function submitAction(
    action: OwnerAction | "force",
    expectedRequestId: string,
  ): Promise<void> {
    if (busy.current || data.type !== "detail") {
      return;
    }
    busy.current = true;
    setSubmission({ type: "pending" });
    try {
      if (action === "force") {
        await force.mutateAsync({
          agentId,
          deletionRequestId: expectedRequestId,
        });
        void utils.computers.invalidate();
        window.location.assign(agentsHref);
        return;
      }
      const updated = await lifecycle.mutateAsync({
        agentId,
        expectedRequestId,
        requestId: crypto.randomUUID(),
        action,
      });
      utils.computers.get.setData({ agentId }, updated);
      actions.complete();
      setSubmission({ type: "ready" });
      void refresh();
    } catch (error) {
      setSubmission({
        type: "error",
        action,
        message:
          action === "delete" || action === "force"
            ? copy.lostSubmission
            : requestErrorLabel(chatCopy(locale), requestError(error)),
      });
      await refresh();
    } finally {
      busy.current = false;
    }
  }
  const actions = useComputerActions({
    pending: submission.type === "pending",
    submit: (action, requestId) => void submitAction(action, requestId),
    reset: () => setSubmission({ type: "ready" }),
  });
  return {
    initial,
    workSessionLimitControl:
      data.type === "detail" && auth.state.type === "AUTHENTICATED"
        ? createElement(WorkSessionLimit, {
            key: data.agent.id,
            agentId: data.agent.id,
            client: workClient,
            locale,
          })
        : null,
    systemPromptControl:
      data.type === "detail" && auth.state.type === "AUTHENTICATED"
        ? createElement(SystemPromptPage, {
            key: `${auth.state.user.id}:${data.agent.id}`,
            agentId: data.agent.id,
            unavailable: detail.isError,
          })
        : null,
    authenticationControl:
      data.type === "detail"
        ? createElement(AgentAuthenticationPage, {
            basePath,
            key: data.agent.id,
            agent: data.agent,
            snapshots: data.authenticationSnapshots,
            unavailable: detail.isError || submission.type === "pending",
          })
        : null,
    integrationControl:
      data.type === "detail" && auth.state.type === "AUTHENTICATED"
        ? createElement(AgentToolsPage, {
            key: `${auth.state.user.id}:${data.agent.id}`,
            agentId: data.agent.id,
            teamId: data.teamId,
          })
        : null,
    access:
      auth.state.type === "AUTHENTICATED" && !revoked
        ? "authorized"
        : auth.state.type === "SIGNED_OUT"
          ? "signedOut"
          : "unavailable",
    basePath,
    data,
    copy,
    profileCopy,
    detailCopy,
    detailsOpened,
    onOpenDetails: () => setDetailsOpened(true),
    onCloseDetails: () => setDetailsOpened(false),
    mobile,
    editor,
    images: images.data ?? { items: [], nextAfter: null },
    imageAfter,
    imagesUnavailable: images.isError || !images.data,
    onEditProfile: () => {
      if (data.type === "detail" && !saving.current) {
        editBase.current = data.agent;
        setEditor({
          type: "editing",
          draft: {
            name: data.agent.name,
            image: data.agent.profileImage,
            paletteKey: data.agent.paletteKey,
          },
          error: null,
        });
      }
    },
    onProfileName: (name) => editDraft({ name }),
    onProfileImage: (id) => {
      const image = images.data?.items.find((item) => item.id === id);
      if (image) {
        editDraft({ image });
      }
    },
    onProfilePalette: (paletteKey) => {
      if (validAgentPalette(paletteKey)) {
        editDraft({ paletteKey });
      }
    },
    onRandomProfilePalette: () => {
      if (editor.type !== "editing" || saving.current) {
        return;
      }
      try {
        editDraft({ paletteKey: randomAgentPalette(editor.draft.paletteKey) });
      } catch {
        setEditor((current) =>
          current.type === "editing"
            ? { ...current, error: profileCopy.randomFailed }
            : current,
        );
      }
    },
    onImagePage: (after) => {
      if (!saving.current) {
        setImageAfter(after);
      }
    },
    onSaveProfile: () => void saveProfile(),
    onCancelProfile: () => {
      if (!saving.current) {
        setEditor({ type: "closed" });
      }
    },
    appearance,
    stale: initial.type === "list" ? list.isError : detail.isError,
    pending: submission.type === "pending",
    error: submission.type === "error" ? submission.message : null,
    failedAction: submission.type === "error" ? submission.action : void 0,
    confirmation: actions.confirmation?.action ?? null,
    onAction: (value) => {
      if (data.type !== "detail") {
        return;
      }
      const requestId = data.agent.computer.requestId;
      actions.select(value, requestId);
    },
    onConfirm: actions.confirm,
    onCancel: actions.cancel,
    onRefresh: () => {
      if (auth.state.type === "SIGNED_OUT") {
        window.location.assign(`${basePath}/login`);
      } else if (auth.state.type === "ERROR") {
        void auth.recheck();
      } else {
        void refresh();
      }
    },
    onLogout: auth.logout,
    formatTime: (value) =>
      formatDisplayDate(value, display.region, display.timeZone, "medium") ??
      displayText(display.language).unavailable,
  };
}
