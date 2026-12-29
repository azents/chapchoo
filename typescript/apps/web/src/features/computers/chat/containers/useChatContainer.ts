"use client";
import {
  InstructionEvidenceContent,
  InstructionEvidenceNotice,
} from "@chapchoo/chat/components/InstructionEvidence";
import { SupplyContent } from "@chapchoo/chat/components/Supply";
import { useChatNotifications } from "@chapchoo/chat/containers/useChatNotifications";
import { useChatSubmissions } from "@chapchoo/chat/containers/useChatSubmissions";
import { useFloatingChat } from "@chapchoo/chat/containers/useFloatingChat";
import { useComposerVoice } from "@chapchoo/chat/containers/useVoiceCall";
import {
  activityStatus,
  chatCopy,
  chatProgressStatus,
  requestErrorLabel,
} from "@chapchoo/chat/copy";
import { instructionEvidenceCopy } from "@chapchoo/chat/instructionEvidenceCopy";
import { modelSelectionCopy } from "@chapchoo/chat/modelSelectionCopy";
import { HeaderControlsContext } from "@chapchoo/ui/AppHeader";
import { AppNavigationContext } from "@chapchoo/ui/AppNavigation";
import {
  computerAttachmentPower,
  computerChatSendAvailable,
} from "@chapchoo/web-core/computer-observation";
import { conversationActivity } from "@chapchoo/web-core/conversation-activity";
import {
  initialQuestionDraft,
  reviewQuestionAnswer,
} from "@chapchoo/web-core/conversation-form";
import { useDisplay } from "@chapchoo/web-core/display-context";
import { useLocale } from "next-intl";
import { useRouter } from "next/navigation";
import {
  createElement,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
} from "react";
import { trpc } from "@/shared/rpc/client";
import {
  requestCode,
  requestError,
  requestReason,
  retryTransientRead,
} from "@/shared/rpc/request-error";
import { useAgentsContainer } from "../../containers/useAgentsContainer";
import { useAgentTasksContainer } from "../../containers/useAgentTasksContainer";
import { chatStatus, chatThinking } from "../chatStatus";
import { useModelSelection } from "../components/ModelSelection";
import { ConversationHistoryPage } from "../ConversationHistoryPage";
import {
  useConversationFileDraft,
  useConversationTaskDraft,
} from "./conversationTaskContext";
import { uploadDraftAttachment } from "./uploadDraftAttachment";
import { useChatCall } from "./useChatCall";
import { useChatFocus } from "./useChatFocus";
import { useChatNavigation } from "./useChatNavigation";
import { useConversationReader } from "./useConversationReader";
import { useMessageReader } from "./useMessageReader";
import { useSupplyContainer } from "./useSupplyContainer";
import type {
  AnswerRequestError,
  ChatFileError,
  ChatInput,
  ChatProps,
  ChatSettingsPage,
  ConversationControls,
  RetainedInputAction,
} from "../types";
import type { RequestError } from "@/shared/rpc/request-error";
import type { QuestionDraft } from "@chapchoo/web-core/conversation-form";
import type {
  ConversationAnswer,
  ConversationRecord,
  ConversationRegion,
  RetainedInputView,
} from "@chapchoo/web-core/conversation-types";

export function useChatContainer(props: ChatInput): ChatProps {
  const baseProduct = useAgentsContainer(props);
  const navigation = useContext(AppNavigationContext);
  const accountControls = useContext(HeaderControlsContext);
  const display = useDisplay();
  const secondaryOverlay = display.opened || Boolean(navigation?.overlayActive);
  const controlled = useChatFocus(baseProduct, secondaryOverlay);
  const product = controlled.product;
  if (product.data.type !== "detail") {
    throw new Error("Chat requires an admitted Agent detail snapshot");
  }
  const agent = product.data.agent;
  const computer = agent.computer;
  const effectAvailable =
    product.access === "authorized" &&
    !product.stale &&
    !product.pending &&
    computerAttachmentPower(computer, product.stale) === "running" &&
    computer.phase === "completed";
  const locale = useLocale();
  const router = useRouter();
  const copy = chatCopy(locale);
  const draftScope = JSON.stringify([
    product.data.identity,
    product.data.teamId,
    agent.id,
  ]);
  const [input, setInput] = useConversationTaskDraft(draftScope);
  const taskSheet = useAgentTasksContainer();
  const [activityOpen, setOpened] = useState(false);
  const [settingsPage, setSettingsPage] = useState<ChatSettingsPage | null>(
    null,
  );
  const [history, setHistory] = useState<{
    initial: ConversationRegion;
    key: string | null;
    olderOnOpen: boolean;
    initialFetch: boolean;
  } | null>(null);
  const opened =
    !history && (activityOpen || taskSheet.route.page !== "preview");
  const chatNavigation = useChatNavigation();
  const [inputError, setInputError] = useState<{
    agentId: string;
    conversationId?: string;
    requestId: string;
    error: RequestError;
  }>();
  const [drafts, setDrafts] = useState<Partial<Record<string, QuestionDraft>>>(
    {},
  );
  const [answerErrors, setAnswerErrors] = useState<
    Partial<Record<string, AnswerRequestError>>
  >({});
  const [stop, setStop] = useState<{
    workId: string;
    requestId: string;
    conversationId: string;
    snapshotId: string;
    state: ConversationControls["stop"];
    error?: RequestError;
  } | null>(null);
  const inputBusy = useRef(false);
  const [fileDraft, setFileDraft] = useConversationFileDraft(draftScope);
  const [uploadProgress, setUploadProgress] = useState<{
    completed: number;
    total: number;
  } | null>(null);
  const stagingFiles = uploadProgress !== null;
  const [fileError, setFileError] = useState<{
    key: string;
    error: ChatFileError;
  } | null>(null);
  const [unsettled, setUnsettled] = useState<{
    agentId: string;
    conversationId?: string;
    requestId: string;
    text: string;
    files: File[];
    fileKey: string;
  } | null>(null);
  const deletionBusy = useRef(false);
  const [inputActions, setInputActions] = useState<
    Partial<Record<string, RetainedInputAction>>
  >({});
  const answerBusy = useRef(new Set<string>());
  const stopBusy = useRef(false);
  const utils = trpc.useUtils();
  const sendMutation = trpc.conversations.send.useMutation({ retry: false });
  const retryMutation = trpc.conversations.retryInput.useMutation({
    retry: false,
  });
  const deleteMutation = trpc.conversations.deleteInput.useMutation({
    retry: false,
  });
  const answerMutation = trpc.conversations.answer.useMutation({
    retry: false,
  });
  const stopMutation = trpc.conversations.stop.useMutation({ retry: false });
  const reader = useConversationReader(
    props.initialConversation,
    product.access === "authorized",
    "activity",
    stop ?? void 0,
    props.initialActivityPending,
    effectAvailable && computer.intent === "running",
    props.initialReadErrors?.activity,
  );
  const region = reader.region;
  const uploadAvailable = region.header.attachmentUploadAvailable === true;
  if (uploadAvailable && fileError?.error === "unavailable") {
    setFileError(null);
  }
  const fileKey = `${agent.id}:${region.header.conversationId ?? ""}`;
  const files =
    fileDraft.key === fileKey ||
    (fileDraft.key === `${agent.id}:` &&
      // First upload may establish the Chat before its HTTP receipt is lost.
      // Keep unresolved files visible; null IDs still block Send. Once a
      // receipt exists it can only be used for the conversation that issued it.
      (!fileDraft.conversationId ||
        fileDraft.conversationId === region.header.conversationId))
      ? fileDraft.files
      : [];
  const messageReader = useMessageReader(
    props.initialMessages,
    props.initial.teamId,
    product.access === "authorized",
    props.initialReadErrors?.messages,
  );
  const [reportRequests, requestReportFocus] = useState(0);
  const lastFocusedReport = useRef("");
  useEffect(() => {
    if (opened) {
      return;
    }
    const hash = window.location.hash;
    if (lastFocusedReport.current === hash) {
      return;
    }
    if (!hash.startsWith("#message-") || messageReader.read !== "ready") {
      return;
    }
    const target = document.getElementById(hash.slice(1));
    if (target) {
      lastFocusedReport.current = hash;
      target.scrollIntoView({ block: "center" });
    } else if (
      messageReader.region.older !== void 0 &&
      messageReader.olderRead === "ready"
    ) {
      messageReader.older();
    }
  }, [messageReader, opened, reportRequests]);
  const { submissions, enqueue, reject } = useChatSubmissions(
    region,
    messageReader.region,
  );
  // The first text Send can create a conversation before its response is lost.
  // Discover the ID from the normal read path, then query the original request.
  const acceptanceConversation =
    unsettled?.conversationId ??
    region.header.conversationId ??
    messageReader.region.conversationId;
  const canCheckAcceptance =
    unsettled != null && Boolean(acceptanceConversation);
  const exactInput = trpc.conversations.inputAcceptance.useQuery(
    {
      agentId: unsettled?.agentId ?? agent.id,
      conversationId: acceptanceConversation ?? "unselected",
      requestId: unsettled?.requestId ?? "unselected",
    },
    {
      enabled: canCheckAcceptance,
      refetchInterval: canCheckAcceptance ? 1500 : false,
      retry: false,
    },
  );
  // Releasing the editor never removes the submission or retries its effect.
  const releaseComposer = useCallback(() => {
    if (!unsettled) {
      return;
    }
    setInput((current) => (current === unsettled.text ? "" : current));
    setFileDraft((current) =>
      current.key === unsettled.fileKey && current.files === unsettled.files
        ? { key: unsettled.fileKey, files: [], uploadIds: [] }
        : current,
    );
    setInputError(void 0);
    setUnsettled(null);
  }, [setFileDraft, setInput, unsettled]);
  useEffect(() => {
    if (!unsettled || !acceptanceConversation) {
      return;
    }
    const { requestId } = unsettled;
    const conversationId = acceptanceConversation;
    const accepted =
      (exactInput.data?.requestId === requestId &&
        exactInput.data.conversationId === conversationId) ||
      region.inputs?.some(
        (item) =>
          item.requestId === requestId &&
          item.conversationId === conversationId,
      ) ||
      (messageReader.region.conversationId === conversationId &&
        messageReader.region.messages.some(
          (item) => item.sourceInputRequestId === requestId,
        ));
    if (!accepted) {
      return;
    }
    releaseComposer();
  }, [
    releaseComposer,
    unsettled,
    acceptanceConversation,
    exactInput.data,
    region.inputs,
    messageReader.region,
  ]);
  const stopTarget = JSON.stringify([
    region.header.conversationId,
    region.header.native?.snapshotId,
    region.header.workId,
  ]);
  const stopAttempts = useRef(new Set<string>());
  const currentStop =
    stop?.workId === region.header.workId &&
    stop?.snapshotId === region.header.native?.snapshotId &&
    stop?.conversationId === region.header.conversationId
      ? stop
      : null;
  // Full records have their own lazy read owner; activity is not a history seed.
  const recentInitial = useRef<ConversationRegion>({
    ...props.initialConversation,
    records: [],
    older: void 0,
    inputOlder: void 0,
  });
  const recentReader = useConversationReader(
    recentInitial.current,
    product.access === "authorized" && opened,
    "history",
    void 0,
    true,
  );
  const floating = useFloatingChat(
    messageReader.region.conversationId ?? "",
    product.access === "authorized",
    messageReader.region.messages,
    {
      source: `${region.header.conversationId}:${region.header.source?.snapshotId ?? ""}`,
      tail: region.records.at(-1)?.anchor ?? null,
    },
  );
  const notificationState = trpc.conversations.notificationState.useQuery(
    { teamId: product.data.teamId, agentId: agent.id },
    {
      enabled: product.access === "authorized",
      retry: retryTransientRead,
      refetchOnWindowFocus: true,
    },
  );
  const notificationAdvance =
    trpc.conversations.advanceReadPosition.useMutation();
  const notificationMute = trpc.conversations.setAgentMute.useMutation();
  const notifications = useChatNotifications({
    enabled: product.access === "authorized",
    reading: !secondaryOverlay && !opened && !history,
    state: notificationState.data?.agents[0],
    region: messageReader.region,
    floating,
    openFrom: messageReader.openFrom,
    advance: (request) =>
      notificationAdvance.mutateAsync({
        scope: request.scope,
        through: request.through && {
          ...request.through,
          order: String(request.through.order),
        },
        visible:
          request.visible?.first && request.visible.last
            ? {
                first: {
                  ...request.visible.first,
                  order: String(request.visible.first.order),
                },
                last: {
                  ...request.visible.last,
                  order: String(request.visible.last.order),
                },
              }
            : void 0,
      }),
    mute: (muted) => notificationMute.mutateAsync({ agentId: agent.id, muted }),
  });
  const supply = useSupplyContainer({
    agentId: agent.id,
    active:
      opened && settingsPage === "supply" && product.access === "authorized",
    applied: region.header.appliedSupply,
    observation: {
      preparation: region.header.preparation,
      savedAuthenticationId: region.header.savedAuthenticationId,
      appliedAuthenticationId: region.header.appliedAuthenticationId,
    },
    unavailable: product.access !== "authorized" || product.stale,
  });
  const conversationId = region.header.conversationId;
  const prompt = trpc.conversations.systemPrompt.useQuery(
    { agentId: agent.id, conversationId: conversationId ?? "" },
    {
      enabled:
        opened &&
        settingsPage === "prompt" &&
        product.access === "authorized" &&
        Boolean(conversationId),
      retry: false,
    },
  );
  const evidenceCopy = instructionEvidenceCopy(locale);
  const promptContent =
    !conversationId || (prompt.isSuccess && !prompt.isFetching)
      ? createElement(InstructionEvidenceContent, {
          copy: evidenceCopy,
          prompt: prompt.data ?? null,
        })
      : createElement(InstructionEvidenceNotice, {
          copy: evidenceCopy,
          onRetry:
            prompt.isError && !prompt.isFetching
              ? () => {
                  void prompt.refetch();
                }
              : void 0,
        });
  const modelSelection = useModelSelection(
    agent.id,
    region.header.conversationId ?? null,
    product.access !== "authorized" || product.stale,
  );
  const activity = conversationActivity(region.header);
  const visibleConversation = messageReader.region.conversationId;
  // A retained transcript can lag a change of conversation. Never send into
  // a different conversation than the one on screen.
  const writable =
    product.access === "authorized" &&
    (!visibleConversation ||
      region.header.conversationId === visibleConversation);
  const canSend =
    !region.header.workspaceMaintenance &&
    writable &&
    computerChatSendAvailable(computer, product.stale || product.pending);
  const nativeWritable =
    writable &&
    effectAvailable &&
    reader.read === "ready" &&
    messageReader.read === "ready" &&
    region.header.conversationId === visibleConversation &&
    region.header.state !== "loading" &&
    activity !== "authenticationRequired";
  const call = useChatCall(
    agent.id,
    messageReader.refresh,
    nativeWritable &&
      region.header.agentId === agent.id &&
      !region.header.workspaceMaintenance,
    product.access === "authorized" && region.header.agentId === agent.id
      ? region.header.conversationId
      : void 0,
    region.header.native?.nativeSessionId,
  );
  const enqueuePending = sendMutation.isPending || unsettled != null;
  const voice = useComposerVoice(call, input, files, enqueuePending);
  const scope = JSON.stringify([
    region.header.agentId,
    region.header.conversationId,
    region.header.source?.snapshotId,
  ]);
  const draftKey = (record: ConversationRecord): string =>
    `${scope}:${record.key}`;
  const inputKey = (value: RetainedInputView): string =>
    JSON.stringify([scope, value.id, value.requestId]);
  function setInputAction(key: string, action?: RetainedInputAction): void {
    setInputActions((all) => {
      const next = { ...all };
      if (action) {
        next[key] = action;
      } else {
        delete next[key];
      }
      return next;
    });
  }
  function currentDraft(record: ConversationRecord): QuestionDraft | null {
    return (
      drafts[draftKey(record)] ??
      (record.question ? initialQuestionDraft(record.question) : null)
    );
  }
  function changeDraft(
    record: ConversationRecord,
    change: (draft: QuestionDraft) => QuestionDraft,
  ): void {
    const key = draftKey(record);
    if (
      !record.question ||
      !nativeWritable ||
      !record.responder ||
      answerBusy.current.has(key) ||
      answerErrors[key]?.correctable === false ||
      record.answer
    ) {
      return;
    }
    const question = record.question;
    setAnswerErrors((all) => ({ ...all, [key]: void 0 }));
    setDrafts((all) => {
      const current = all[key] ?? initialQuestionDraft(question);
      return current.state === "editing" || current.state === "invalid"
        ? { ...all, [key]: { ...change(current), state: "editing" } }
        : all;
    });
  }
  async function stageFiles(selected: File[]): Promise<void> {
    if (!writable || inputBusy.current || unsettled || !selected.length) {
      return;
    }
    if (files.length + selected.length > 16) {
      setFileError({ key: fileKey, error: "count" });
      return;
    }
    inputBusy.current = true;
    const key = files.length ? fileDraft.key : fileKey;
    let destination =
      region.header.conversationId ??
      (files.length ? fileDraft.conversationId : void 0);
    const description = [...files, ...selected];
    const ids = [
      ...(files.length ? fileDraft.uploadIds : []),
      ...selected.map(() => null),
    ];
    const update = (): void =>
      setFileDraft({
        key,
        conversationId: destination,
        files: description,
        uploadIds: [...ids],
      });
    setFileError(null);
    update();
    setUploadProgress({ completed: 0, total: selected.length });
    let completed = 0;
    try {
      for (const [index, file] of selected.entries()) {
        const receipt = await uploadDraftAttachment(
          product.basePath,
          agent.id,
          file,
          destination,
        ).catch(() => "upload" as const);
        if (typeof receipt === "string") {
          setFileError({ key, error: receipt });
          // No retry of the failed transfer. Stage the other selections so
          // removing the failed file can unblock the existing draft.
          continue;
        }
        destination = receipt.conversationId;
        ids[files.length + index] = receipt.uploadId;
        update();
        completed++;
        setUploadProgress({ completed, total: selected.length });
      }
    } catch {
      setFileError({ key, error: "upload" });
    } finally {
      setUploadProgress(null);
      inputBusy.current = false;
    }
  }
  async function send(): Promise<void> {
    const text = input;
    if (!canSend || inputBusy.current || unsettled || !text.trim()) {
      return;
    }
    const uploadIds = files.length
      ? fileDraft.uploadIds.filter((id): id is string => id !== null)
      : [];
    if (uploadIds.length !== files.length) {
      setFileError({ key: fileDraft.key, error: "upload" });
      return;
    }
    inputBusy.current = true;
    setInputError(void 0);
    setFileError(null);
    const requestId = crypto.randomUUID();
    const target = {
      agentId: agent.id,
      conversationId:
        region.header.conversationId ??
        (files.length ? fileDraft.conversationId : void 0),
      snapshotId: region.header.source?.snapshotId,
      requestId,
      text,
    };
    enqueue({
      ...target,
      files,
      awaitingFirstHeader:
        !region.header.conversationId && Boolean(target.conversationId),
    });
    floating.followLatest();
    try {
      if ((await call?.waitForEnd?.()) === false) {
        reject(requestId);
        setInputError({
          agentId: target.agentId,
          conversationId: target.conversationId,
          requestId,
          error: "rejected",
        });
        return;
      }
      await sendMutation.mutateAsync({
        ...target,
        ...(uploadIds.length ? { uploadIds } : {}),
      });
      setInput((current) => (current === text ? "" : current));
      setFileDraft((current) =>
        current.files === files
          ? { key: current.key, files: [], uploadIds: [] }
          : current,
      );
      floating.followLatest();
    } catch (error) {
      const outcome = requestError(error);
      if (outcome === "rejected") {
        reject(requestId);
      }
      const reason = requestReason(error);
      if (
        outcome === "rejected" &&
        uploadIds.length &&
        reason === "DOMAIN_REASON_ATTACHMENT_RESELECTION_REQUIRED"
      ) {
        setFileError({ key: fileDraft.key, error: "reselect" });
        setFileDraft((current) =>
          current.files === files
            ? { ...current, uploadIds: current.uploadIds.map(() => null) }
            : current,
        );
        return;
      }
      const limit =
        reason === "DOMAIN_REASON_ATTACHMENT_FILE_BYTES"
          ? "fileBytes"
          : reason === "DOMAIN_REASON_ATTACHMENT_MESSAGE_BYTES"
            ? "messageBytes"
            : reason === "DOMAIN_REASON_ATTACHMENT_COUNT"
              ? "count"
              : null;
      if (uploadIds.length && limit && outcome === "rejected") {
        setFileError({ key: fileDraft.key, error: limit });
        return;
      }
      if (outcome !== "rejected") {
        setUnsettled({
          ...target,
          files,
          fileKey: fileDraft.key,
        });
      } else {
        setInputError({
          agentId: target.agentId,
          conversationId: target.conversationId,
          requestId,
          error: outcome,
        });
      }
    } finally {
      inputBusy.current = false;
    }
    await refreshAfterEffect();
  }
  function currentFailedInput(
    value: RetainedInputView,
  ): RetainedInputView | null {
    return (
      region.inputs?.find(
        (item) =>
          item.id === value.id &&
          item.requestId === value.requestId &&
          item.conversationId === region.header.conversationId &&
          item.observation === "failed",
      ) ?? null
    );
  }
  async function retryInput(value: RetainedInputView): Promise<void> {
    const current = currentFailedInput(value);
    if (!current || deletionBusy.current || !writable) {
      return;
    }
    deletionBusy.current = true;
    const snapshotId = region.header.source?.snapshotId;
    const key = inputKey(current);
    setInputAction(key, { operation: "retry" });
    try {
      await retryMutation.mutateAsync({
        source: {
          agentId: agent.id,
          conversationId: current.conversationId,
          snapshotId,
        },
        originalInputId: current.id,
        originalRequestId: current.requestId,
        requestId: crypto.randomUUID(),
      });
      reader.removeInput(current.id, current.conversationId, snapshotId);
      floating.followLatest();
      setInputAction(key, void 0);
    } catch (error) {
      // Atomic replacement keeps the original failed item if admission fails.
      // A lost response is resolved only by queried queue rows, never replay.
      setInputAction(key, { operation: "retry", error: requestError(error) });
    } finally {
      deletionBusy.current = false;
    }
    await refreshAfterEffect();
  }
  async function deleteInput(value: RetainedInputView): Promise<void> {
    const current = currentFailedInput(value);
    if (
      !current ||
      deletionBusy.current ||
      product.access !== "authorized" ||
      product.stale ||
      reader.read !== "ready"
    ) {
      return;
    }
    deletionBusy.current = true;
    const snapshotId = region.header.source?.snapshotId;
    const key = inputKey(current);
    setInputAction(key, { operation: "delete" });
    try {
      await deleteMutation.mutateAsync({
        source: {
          agentId: agent.id,
          conversationId: current.conversationId,
          snapshotId: region.header.source?.snapshotId,
        },
        requestId: current.requestId,
      });
      reader.removeInput(current.id, current.conversationId, snapshotId);
      setInputAction(key, void 0);
    } catch (error) {
      // Leave queried queue state authoritative. Repeating an explicit Delete
      // is idempotent; polling never repeats the mutation.
      setInputAction(key, { operation: "delete", error: requestError(error) });
    } finally {
      deletionBusy.current = false;
    }
    await refreshAfterEffect();
  }
  async function answer(
    record: ConversationRecord,
    explicit?: ConversationAnswer,
  ): Promise<void> {
    const key = draftKey(record);
    const draft = currentDraft(record);
    const source = region.header.source;
    const target = region.header.native;
    if (
      !nativeWritable ||
      !source ||
      !target ||
      !record.question ||
      !record.responder ||
      record.answer ||
      !draft ||
      (draft.state !== "editing" && draft.state !== "invalid") ||
      answerErrors[key]?.correctable === false ||
      answerBusy.current.has(key)
    ) {
      return;
    }
    const reviewed = explicit
      ? { answer: explicit, errors: {} }
      : reviewQuestionAnswer(record.question, draft);
    if (!reviewed.answer) {
      setDrafts((all) => ({
        ...all,
        [key]: { ...draft, errors: reviewed.errors },
      }));
      return;
    }
    const value = reviewed.answer;
    const requestId = crypto.randomUUID();
    answerBusy.current.add(key);
    setAnswerErrors((all) => ({ ...all, [key]: void 0 }));
    setDrafts((all) => ({
      ...all,
      [key]: { ...draft, errors: {}, state: "sending" },
    }));
    try {
      const result = await answerMutation.mutateAsync({
        source,
        target,
        responderToken: record.responder.token,
        requestId,
        answer: value,
      });
      setDrafts((all) => ({
        ...all,
        [key]: {
          ...draft,
          state: result.delivery === "rejected" ? "rejected" : "accepted",
          answer: value,
          delivery:
            result.delivery === "possible" ? "accepted" : result.delivery,
        },
      }));
    } catch (error) {
      // A missing response does not make a single-use native responder reusable.
      const invalid = requestCode(error) === "BAD_REQUEST";
      setAnswerErrors((all) => ({
        ...all,
        [key]: { requestId, error: requestError(error), correctable: invalid },
      }));
      setDrafts((all) => ({
        ...all,
        [key]: { ...draft, state: invalid ? "invalid" : "editing" },
      }));
    } finally {
      answerBusy.current.delete(key);
    }
    await refreshAfterEffect();
  }
  async function stopWork(): Promise<void> {
    const { native: source, conversationId, workId } = region.header;
    if (
      !effectAvailable ||
      !source ||
      !conversationId ||
      !workId ||
      stopBusy.current ||
      stopAttempts.current.has(stopTarget)
    ) {
      return;
    }
    stopBusy.current = true;
    const requestId = crypto.randomUUID();
    const reference = {
      workId,
      requestId,
      conversationId,
      snapshotId: source.snapshotId,
    };
    stopAttempts.current.add(stopTarget);
    setStop({ ...reference, state: "submitting" });
    try {
      const result = await stopMutation.mutateAsync({
        agentId: agent.id,
        conversationId,
        requestId,
        target: { source, workId },
      });
      setStop({ ...reference, state: result.observation });
    } catch (error) {
      setStop({ ...reference, state: "idle", error: requestError(error) });
    } finally {
      stopBusy.current = false;
    }
    await refreshAfterEffect();
  }
  async function refreshAfterEffect(): Promise<void> {
    // Read failures cannot withdraw an acknowledged effect or authorize replay.
    try {
      await Promise.all([
        utils.conversations.activity.invalidate(),
        utils.conversations.messages.invalidate(),
        utils.conversations.region.invalidate(),
      ]);
    } catch {
      // The read owner publishes read failures independently of effect receipts.
    }
    reader.refresh();
    messageReader.refresh();
    recentReader.refresh();
  }
  const retainedStop =
    currentStop && region.stop?.requestId === currentStop.requestId
      ? region.stop
      : void 0;
  const conversation: ConversationControls = {
    submissions,
    region,
    read: reader.read,
    readingOlder: reader.readingOlder,
    olderRead: reader.olderRead,
    paginationReset: reader.paginationReset,
    stop: retainedStop?.observation ?? currentStop?.state ?? "idle",
    stopError: retainedStop ? void 0 : currentStop?.error,
    answerErrors: Object.fromEntries(
      region.records.map((record) => [
        record.key,
        answerErrors[draftKey(record)],
      ]),
    ),
    drafts: Object.fromEntries(
      region.records
        .map((record) => [record.key, currentDraft(record)])
        .filter(
          (entry): entry is [string, QuestionDraft] =>
            typeof entry[0] === "string" && entry[1] !== null,
        ),
    ),
    onRead: reader.refresh,
    inputActions: Object.fromEntries(
      (region.inputs ?? []).map((item) => [
        item.requestId,
        inputActions[inputKey(item)],
      ]),
    ),
    inputDeletable:
      product.access === "authorized" &&
      !product.stale &&
      reader.read === "ready",
    inputRetryDisabled: !canSend,
    onRetryInput: (value) => {
      const current = currentFailedInput(value);
      if (current && !deletionBusy.current && canSend) {
        void retryInput(current);
      }
    },
    onDeleteInput: (value) => {
      void deleteInput(value);
    },
    onOlder: () => {
      floating.preserveHistory();
      reader.older();
    },
    onLatest: () => {
      reader.latest();
      floating.followLatest();
    },
    onHistory: (record) => {
      setOpened(false);
      setHistory({
        initial: recentReader.region,
        key: record?.key ?? null,
        olderOnOpen: false,
        initialFetch: recentReader.read !== "ready",
      });
    },
    onQuestionOption: (record, optionId) =>
      changeDraft(record, (draft) => ({ ...draft, optionId, errors: {} })),
    onQuestionField: (record, name, value) =>
      changeDraft(record, (draft) => {
        const fields = { ...draft.fields };
        if (value === null) {
          delete fields[name];
        } else {
          return { ...draft, fields: { ...fields, [name]: value }, errors: {} };
        }
        return { ...draft, fields, errors: {} };
      }),
    onAnswer: (record, value) => {
      void answer(record, value);
    },
  };
  const presentation = chatStatus({
    computer,
    activity,
    foreground: region.header.foreground,
    read: reader.read,
    stale: product.stale || product.access !== "authorized" || product.pending,
    workspaceMaintenance: region.header.workspaceMaintenance,
    codexLaunchFailure: region.header.codexLaunchFailure,
    computerCopy: product.copy,
    activityLabel: (value) => activityStatus(copy, value),
    progress: reader.currentActivity ? region.header.progress : void 0,
    progressLabel: (value) => chatProgressStatus(copy, value),
    waitingForInput:
      reader.currentActivity &&
      (region.header.waitingForInput ||
        region.records.some(
          (record) =>
            record.kind === "request" && record.responder && !record.answer,
        )),
    withdrawing:
      conversation.stop !== "idle" && conversation.stop !== "rejected",
  });
  return {
    onOpenAgentDetails: (event) => {
      if (
        event.defaultPrevented ||
        event.button !== 0 ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.altKey
      ) {
        return;
      }
      const href = event.currentTarget.getAttribute("href");
      if (href) {
        event.preventDefault();
        router.push(href);
      }
    },
    product,
    agent,
    voice,
    copy,
    navigation,
    accountControls,
    modelSelection,
    taskSheet: {
      ...taskSheet,
      timeZone: display.value.timeZone,
      rejected: (error) => requestError(error) === "rejected",
      openChat: (context) => {
        if (context?.history) {
          conversation.onHistory();
          return;
        }
        lastFocusedReport.current = "";
        taskSheet.navigate({ page: "preview" }, true, context?.reportId);
        if (context?.reportId) {
          requestReportFocus((count) => count + 1);
        }
        setOpened(false);
      },
    },
    settingsPages: {
      page: settingsPage,
      onPageChange: setSettingsPage,
      backLabel: modelSelectionCopy(locale).back,
      supply: {
        title: supply.copy.title,
        content: createElement(SupplyContent, supply),
      },
      prompt: { title: copy.systemPrompt, content: promptContent },
    },
    secondaryOverlay,
    agentNavigation: navigation?.content,
    conversation,
    notifications,
    messages: {
      region: messageReader.region,
      read: messageReader.read,
      olderRead: messageReader.olderRead,
      readingOlder: messageReader.readingOlder,
      paginationReset: messageReader.paginationReset,
      onRead: messageReader.refresh,
      onOlder: () => {
        floating.preserveHistory();
        messageReader.older();
      },
      onLatest: () => {
        messageReader.latest();
        floating.followLatest(true);
      },
    },
    recentRecords: recentReader.region,
    recentRead: recentReader.read,
    onReadRecent: recentReader.refresh,
    input: enqueuePending ? "" : input,
    files: {
      selected: files,
      failedNames: stagingFiles
        ? []
        : files
            .filter((_, index) => !fileDraft.uploadIds[index])
            .map((file) => file.name),
      uploadProgress: uploadProgress ?? void 0,
      selecting:
        writable && !unsettled && !stagingFiles && !sendMutation.isPending,
      error:
        fileError?.key === fileKey ||
        (files.length > 0 && fileError?.key === fileDraft.key)
          ? fileError.error
          : !stagingFiles &&
              files.some((_, index) => !fileDraft.uploadIds[index])
            ? "upload"
            : null,
      openPicker: () => {
        if (!writable || inputBusy.current || unsettled) {
          return false;
        }
        if (!uploadAvailable) {
          setFileError({ key: fileKey, error: "unavailable" });
          return false;
        }
        setFileError(null);
        return true;
      },
      add: (selected) => {
        void stageFiles(selected);
      },
      remove: (index) => {
        if (inputBusy.current || unsettled) {
          return;
        }
        setFileDraft({
          ...fileDraft,
          files: files.filter((_, position) => position !== index),
          uploadIds: fileDraft.uploadIds.filter(
            (_, position) => position !== index,
          ),
        });
        setFileError(null);
      },
    },
    onSetAside: unsettled ? releaseComposer : void 0,
    enqueuePending,
    inputError:
      inputError?.agentId === agent.id &&
      (inputError.conversationId === region.header.conversationId ||
        !inputError.conversationId) &&
      !region.inputs?.some((item) => item.requestId === inputError.requestId) &&
      !messageReader.region.messages.some(
        (message) => message.sourceInputRequestId === inputError.requestId,
      )
        ? requestErrorLabel(copy, inputError.error)
        : void 0,
    activity: reader.read === "error" ? "unavailable" : activity,
    thinking: chatThinking({
      computer,
      header: region.header,
      records: region.records,
      read: reader.read,
      stale: product.stale,
      authorized: product.access === "authorized",
      stop: conversation.stop,
    }),
    writable,
    nativeWritable,
    stoppable:
      effectAvailable && Boolean(region.header.native && region.header.workId),
    stopDisabled: stopAttempts.current.has(stopTarget),
    sendable:
      canSend &&
      !unsettled &&
      !stagingFiles &&
      (!files.length || fileDraft.uploadIds.every((id) => id !== null)) &&
      !sendMutation.isPending &&
      Boolean(input.trim()),
    status: presentation.label,
    statusLoading: presentation.refreshing || unsettled != null,
    statusWorking: presentation.working,
    activityError: presentation.issue
      ? {
          title: presentation.label,
          description:
            presentation.issue === "authenticationRequired"
              ? copy.authenticationRequiredDetail
              : presentation.issue === "executableMissing"
                ? copy.codexExecutableMissingDetail
                : copy.codexSpawnFailedDetail,
        }
      : void 0,
    opened,
    ...chatNavigation,
    floating,
    historyOpened: history !== null,
    historyContent: history
      ? createElement(ConversationHistoryPage, {
          initial: history.initial,
          initialFocus: history.key,
          olderOnOpen: history.olderOnOpen,
          initialFetch: history.initialFetch,
          copy,
          agentName: agent.name,
        })
      : null,
    onCloseHistory: () => {
      setHistory(null);
      setOpened(true);
    },
    focus: controlled.focus,
    onOpen: () => setOpened(true),
    onClose: () => {
      if (!modelSelection.busy) {
        modelSelection.leave();
        setSettingsPage(null);
        if (taskSheet.route.page !== "preview") {
          taskSheet.navigate({ page: "preview" }, true);
        }
        setOpened(false);
      }
    },
    onInput: (value) => {
      setInput(value);
      setInputError(void 0);
    },
    onSend: () => {
      void send();
    },
    onStop: () => {
      void stopWork();
    },
  };
}
