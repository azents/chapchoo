import { conversationStatus } from "@chapchoo/chat/chatStatus";
import { chatStatus, chatThinking } from "@chapchoo/chat/hostedChatStatus";
import { Chat } from "@chapchoo/chat/components/Chat";
import { ComputerControls } from "@chapchoo/chat/components/ComputerControls";
import { ConversationHistory } from "@chapchoo/chat/components/ConversationHistory";
import { computerDetailCopy } from "@chapchoo/chat/computerDetailCopy";
import {
  useComposerVoice,
  useVoiceCall,
} from "@chapchoo/chat/containers/useVoiceCall";
import { useChatFocus } from "@chapchoo/chat/containers/useChatFocus";
import { useChatNotifications } from "@chapchoo/chat/containers/useChatNotifications";
import { ChangesContext } from "@chapchoo/chat/changes";
import { useConversationReader } from "@chapchoo/chat/containers/useConversationReader";
import { useFloatingChat } from "@chapchoo/chat/containers/useFloatingChat";
import { useHistoryScroll } from "@chapchoo/chat/containers/useHistoryScroll";
import { useChatSubmissions } from "@chapchoo/chat/containers/useChatSubmissions";
import { useMessageReader } from "@chapchoo/chat/containers/useMessageReader";
import {
  activityStatus,
  chatCopy,
  chatProgressStatus,
  requestErrorLabel,
} from "@chapchoo/chat/copy";
import { ConfirmationDialog } from "@chapchoo/ui/ConfirmationDialog";
import {
  computerAttachmentPower,
  computerChatSendAvailable,
} from "@chapchoo/web-core/computer-observation";
import { computerCopy } from "@chapchoo/web-core/computer-messages";
import { conversationActivity } from "@chapchoo/web-core/conversation-activity";
import {
  initialQuestionDraft,
  reviewQuestionAnswer,
} from "@chapchoo/web-core/conversation-form";
import { Alert, Button, Group, Stack, Text } from "@mantine/core";
import { useNativeNotification } from "./useNativeNotification";
import {
  nativeNotificationCopy,
  nativeNotifications,
} from "./nativeNotifications";
import type { NativeNotification } from "./nativeNotifications";
import {
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { desktopError } from "./desktop";
import { agentTaskClient } from "@chapchoo/chat/agentTaskClient";
import { type TaskRoute } from "@chapchoo/chat/AgentTasks";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { invokeClient } from "./clientProtocol";
import { connectionError, connectionErrorKind } from "./clientConnections";
import type { RetainedChat } from "./readCache";
import { remoteChat } from "./clientChat";
import { remoteFiles } from "./clientFiles";
import type { ClientScope } from "./clientProtocol";
import { desktopVoice } from "./desktopVoice";
import {
  desktopNotifications,
  useDesktopNotifications,
} from "./desktopNotifications";
import { desktopChat, desktopChatFiles } from "./desktopChat";
import type { ChatOperations } from "./desktopChat";
import { chatRequestError as errorKind } from "./chatRequestError";
import { useDesktopChatSettings } from "./useDesktopChatSettings";
import { useRemoteComputer } from "./useRemoteComputer";
import type { ReadConversationRegion } from "@chapchoo/chat/containers/useConversationReader";
import type { ChatCopy } from "@chapchoo/chat/copy";
import type {
  AnswerRequestError,
  ChatFileError,
  ChatProps,
  ConversationControls,
  RequestError,
  RetainedInputAction,
} from "@chapchoo/chat/types";
import type { QuestionDraft } from "@chapchoo/web-core/conversation-form";
import type { ConversationMessageRegion } from "@chapchoo/web-core/conversation-message-types";
import type {
  ConversationAnswer,
  ConversationRecord,
  ConversationRegion,
  RetainedInputView,
} from "@chapchoo/web-core/conversation-types";
import type { MouseEvent, ReactElement } from "react";
import type { Agent, CodexSource } from "./desktop";

interface ChatSend {
  agentId: string;
  conversationId?: string;
  requestId: string;
  text: string;
  files: File[];
}

export type PendingChatSend =
  | { request: ChatSend; state: "sending" | "accepted" }
  | { request: ChatSend; state: "unknown" | "rejected"; failure: unknown };

export type UpdateChatSend = (
  agentId: string,
  update: (active: PendingChatSend | undefined) => PendingChatSend | undefined,
) => void;

interface DesktopChatProps {
  agent: Agent;
  source: CodexSource;
  onSource: (source: CodexSource) => void;
  pending: PendingChatSend | undefined;
  updateSend: UpdateChatSend;
  onDetails: () => void;
  scope?: ClientScope;
  retained: RetainedChat;
  notification?: NativeNotification;
  clearNotification: () => void;
  onDenied: () => void;
}

function regionReader(operations: ChatOperations): ReadConversationRegion {
  return (input, surface) =>
    surface === "activity"
      ? operations.activity(input)
      : operations.history(input);
}

function emptyRegion(agentId: string): ConversationRegion {
  return {
    header: { agentId, state: "notStarted", foreground: "unavailable" },
    records: [],
    renderedAt: Date.now(),
  };
}

function attachmentError(failure: unknown): ChatFileError | undefined {
  switch (failure) {
    case "upload":
      return "upload";
    case "attachment_file_bytes":
      return "fileBytes";
    case "attachment_message_bytes":
      return "messageBytes";
    case "attachment_count":
      return "count";
    default:
      return undefined;
  }
}

interface HistoryState {
  initial: ConversationRegion;
  key: string | null;
}

function DesktopHistory({
  initial,
  focus,
  agentName,
  copy,
  readRegion,
}: {
  readRegion: ReadConversationRegion;
  initial: ConversationRegion;
  focus: string | null;
  agentName: string;
  copy: ChatCopy;
}): ReactElement {
  const reader = useConversationReader(
    readRegion,
    initial,
    true,
    "history",
    undefined,
    true,
    false,
    false,
    false,
  );
  const scroll = useHistoryScroll(focus, reader.region);
  return (
    <ConversationHistory
      agentName={agentName}
      copy={copy}
      scroll={scroll}
      controls={{
        region: reader.region,
        read: reader.read,
        olderRead: reader.olderRead,
        readingOlder: reader.readingOlder,
        paginationReset: reader.paginationReset,
        stop: "idle",
        drafts: {},
        onRead: reader.refresh,
        onOlder: () => {
          scroll.preserveHistory();
          reader.older();
        },
        onLatest: () => {
          reader.latest();
          scroll.followLatest();
        },
        onHistory: () => {},
        onQuestionField: () => {},
        onQuestionOption: () => {},
        onAnswer: () => {},
      }}
    />
  );
}

interface StopAttempt {
  workId: string;
  conversationId: string;
  snapshotId: string;
  requestId: string;
  state: ConversationControls["stop"];
  error?: RequestError;
}

export function DesktopChat({
  agent,
  source,
  onSource,
  pending,
  updateSend,
  onDetails,
  scope,
  retained,
  onDenied,
  notification,
  clearNotification,
}: DesktopChatProps): ReactElement {
  const operations = useMemo<ChatOperations>(
    () => (scope ? remoteChat(scope) : desktopChat),
    [scope],
  );
  const files = useMemo(
    () => (scope ? remoteFiles(scope) : desktopChatFiles),
    [scope],
  );
  const readRegion = useMemo(() => regionReader(operations), [operations]);
  const locale = navigator.language || "en";
  const copy = chatCopy(locale);
  const [initial] = useState(() => emptyRegion(agent.id));
  const [initialMessages] = useState<ConversationMessageRegion>(() => ({
    agentId: agent.id,
    messages: [],
    window: { type: "latest" },
    through: 0n,
    renderedAt: Date.now(),
  }));
  const [opened, setOpened] = useState(false);
  const tasks = useMemo(
    () =>
      agentTaskClient(async (operation, payload) => {
        const args = { operation, payload: Array.from(payload) };
        const data = scope
          ? await invokeClient<number[]>(scope, "desktop_task_call", args)
          : await invoke<number[]>("desktop_local_task_call", args);
        return Uint8Array.from(data);
      }),
    [scope],
  );
  const [taskRoute, navigateTask] = useState<TaskRoute>({ page: "preview" });
  const [taskUpdates, setTaskUpdates] = useState(0);
  useEffect(() => {
    if (!opened || scope) return;
    let current = true;
    const listener = listen("local-agent-change", () => {
      if (current) setTaskUpdates((value) => value + 1);
    });
    return (): void => {
      current = false;
      void listener.then((stop) => stop()).catch(() => undefined);
    };
  }, [scope, opened]);
  const [computerDetails, setComputerDetails] = useState(false);
  const remote = useRemoteComputer(scope);
  const computer = remote.computer;
  const powerCopy = computerCopy(locale);
  const confirmation = remote.actions.confirmation;
  const [history, setHistory] = useState<HistoryState>();
  const activeDraft =
    pending?.state !== "accepted" ? pending?.request : undefined;
  const [input, setInput] = useState(activeDraft?.text ?? retained.draft);
  useEffect(() => {
    retained.draft = input;
  }, [input, retained]);
  const readingPosition = useMemo(
    () => ({
      read: (): RetainedChat["position"] => retained.position,
      save: (position: RetainedChat["position"]): void => {
        retained.position = position;
      },
    }),
    [retained],
  );
  const deny = useCallback(
    (failure: unknown): boolean => {
      const kind = connectionErrorKind(failure);
      if (
        !scope ||
        ![
          "access_denied",
          "sign_in_required",
          "account_removed",
          "session_changed",
        ].includes(kind)
      )
        return false;
      onDenied();
      return true;
    },
    [onDenied, scope],
  );
  const [selected, setSelected] = useState<File[]>(
    activeDraft?.files ?? retained.draftFiles,
  );
  useEffect(() => {
    retained.draftFiles = selected;
  }, [retained, selected]);
  const unsettled =
    pending?.state === "sending" || pending?.state === "unknown";
  const [error, setError] = useState<RequestError>();
  const [nativeError, setNativeError] = useState<string>();
  const [fileError, setFileError] = useState<ChatFileError | null>(null);
  const [uploadProgress, setUploadProgress] =
    useState<ChatProps["files"]["uploadProgress"]>();
  const [sending, setSending] = useState(false);
  const [stop, setStop] = useState<StopAttempt>();
  const [drafts, setDrafts] = useState<Partial<Record<string, QuestionDraft>>>(
    {},
  );
  const [answerErrors, setAnswerErrors] = useState<
    Partial<Record<string, AnswerRequestError>>
  >({});
  const [inputActions, setInputActions] = useState<
    Partial<Record<string, RetainedInputAction>>
  >({});
  const [resuming, setResuming] = useState(false);
  const inputBusy = useRef(false);
  const inputActionBusy = useRef(false);
  const answerBusy = useRef(new Set<string>());
  const stopAttempts = useRef(new Set<string>());
  const { focus, captureNestedOpener } = useChatFocus();
  const reader = useConversationReader(
    readRegion,
    initial,
    true,
    "activity",
    stop,
    true,
    true,
    false,
    false,
  );
  const messages = useMessageReader(
    operations.messages,
    initialMessages,
    true,
    false,
    true,
    retained.messages,
    scope ? deny : undefined,
  );
  const [taskReport, setTaskReport] = useState<string>();
  useEffect(() => {
    if (opened || !taskReport || messages.read !== "ready") return;
    const target = document.getElementById(
      `message-${encodeURIComponent(taskReport)}`,
    );
    if (target) {
      setTaskReport(undefined);
      target.scrollIntoView({ block: "center" });
    } else if (
      messages.region.older !== undefined &&
      messages.olderRead === "ready"
    ) {
      messages.older();
    }
  }, [messages, opened, taskReport]);
  const recent = useConversationReader(
    readRegion,
    initial,
    opened,
    "history",
    undefined,
    true,
    false,
    false,
    false,
  );
  const region = reader.region;
  const { submissions, enqueue, reject } = useChatSubmissions(
    region,
    messages.region,
    pending?.request,
    retained,
  );
  const header = region.header;
  const activity = conversationActivity(header);
  const { conversationId, native, workId } = header;
  const snapshot = header.source?.snapshotId;
  const transcript = messages.region.conversationId;
  const writable =
    reader.read === "ready" &&
    messages.read === "ready" &&
    (!transcript || conversationId === transcript);
  const canSend =
    !header.workspaceMaintenance &&
    writable &&
    (!scope ||
      computerChatSendAvailable(computer, remote.stale || remote.pending));
  const effectReady =
    reader.currentActivity &&
    reader.read === "ready" &&
    header.state === "ready" &&
    activity !== "authenticationRequired";
  const nativeWritable =
    writable &&
    effectReady &&
    messages.read === "ready" &&
    conversationId === transcript;
  const attachmentAccess = useMemo(
    () => files.forAgent(agent.id),
    [agent.id, files],
  );
  const uploadAvailable = header.attachmentUploadAvailable === true;
  const { settingsPages, modelSelection } = useDesktopChatSettings(
    operations,
    Boolean(scope),
    agent.id,
    header,
    source,
    onSource,
    opened,
    locale,
  );
  const floating = useFloatingChat(
    transcript ?? "",
    true,
    messages.region.messages,
    {
      source: JSON.stringify([conversationId, snapshot]),
      tail: region.records.at(-1)?.anchor ?? null,
    },
    readingPosition,
  );
  const changes = useContext(ChangesContext);
  const notificationAPI = useMemo(() => desktopNotifications(scope), [scope]);
  const readNotifications = useCallback(
    () =>
      notificationAPI.read({
        teamId: scope?.workspaceId,
        agentId: agent.id,
        limit: 1,
      }),
    [agent.id, notificationAPI, scope?.workspaceId],
  );
  const notificationState = useDesktopNotifications(
    scope,
    changes,
    true,
    readNotifications,
  );
  const notifications = useChatNotifications({
    enabled: true,
    reading: !opened && !taskReport && !notification,
    state: notificationState.value?.agents[0],
    region: messages.region,
    floating,
    openFrom: messages.openFrom,
    advance: async (request) => {
      await notificationAPI.advance(request);
      notificationState.refresh();
      const range = request.visible;
      const last = request.through?.order ?? range?.last?.order;
      if (last !== undefined) {
        void nativeNotifications
          .removeAlerts({
            kind: "read",
            account: scope?.account ?? null,
            agentId: agent.id,
            conversationId: request.scope.conversationId,
            first: request.through ? undefined : range?.first?.order.toString(),
            last: last.toString(),
          })
          .catch(() => undefined);
      }
    },
    mute: async (muted) => {
      await notificationAPI.mute(muted, agent.id);
      notificationState.refresh();
    },
  });
  const notificationsMuted = notificationState.value?.agents[0]?.muted;
  const notificationAccount = scope?.account ?? null;
  useEffect(() => {
    if (!notificationsMuted) return;
    void nativeNotifications
      .removeAlerts({
        kind: "muted",
        account: notificationAccount,
        agentId: agent.id,
      })
      .catch(() => undefined);
  }, [agent.id, notificationAccount, notificationsMuted]);
  const refreshChat = useRef(() => {});
  refreshChat.current = (): void => {
    reader.refresh();
    messages.refresh();
    recent.refresh();
  };
  const notificationCopy = nativeNotificationCopy(locale);
  const [replyToResend, setReplyToResend] = useState<string>();
  const nativeNotification = useNativeNotification({
    host: scope,
    agentId: agent.id,
    conversationId,
    snapshot,
    ready: reader.read === "ready" && messages.read === "ready",
    activityReady: reader.currentActivity,
    writable: canSend && !sending && !unsettled,
    notification,
    clear: clearNotification,
    region: messages.region,
    records: region.records,
    operations,
    openFrom: messages.openFrom,
    preserveHistory: floating.preserveHistory,
    refresh: () => refreshChat.current(),
  });

  const call = useVoiceCall(
    desktopVoice(scope),
    agent.id,
    messages.refresh,
    nativeWritable && !header.workspaceMaintenance,
    conversationId,
    native?.nativeSessionId,
    scope ? JSON.stringify([scope.account, scope.workspaceId]) : undefined,
  );
  const enqueuePending = sending || Boolean(unsettled);
  const voice = useComposerVoice(call, input, selected, enqueuePending);

  const [prepareAttempt, setPrepareAttempt] = useState(0);
  const [prepareError, setPrepareError] = useState<string>();
  useEffect(() => {
    if (!operations.prepare) return;
    let active = true;
    void operations.prepare(agent.id).then(
      () => {
        if (active) refreshChat.current();
      },
      (failure: unknown) => {
        if (active) setPrepareError(desktopError(failure));
      },
    );
    return (): void => {
      active = false;
    };
  }, [agent.id, operations, prepareAttempt]);

  useEffect(() => {
    if (!pending || pending.state === "sending") return;
    const { request } = pending;
    const acknowledge = (next?: PendingChatSend): void => {
      updateSend(request.agentId, (current) =>
        current?.request.requestId === request.requestId ? next : current,
      );
    };
    if (pending.state === "accepted") {
      setInput((value) => (value === request.text ? "" : value));
      setSelected((value) => (value === request.files ? [] : value));
      setError(undefined);
      setNativeError(undefined);
      refreshChat.current();
      acknowledge();
      return;
    }
    if (pending.state === "rejected") {
      const failure = "failure" in pending ? pending.failure : undefined;
      const limit = attachmentError(failure);
      if (limit) setFileError(limit);
      else if (
        failure === "local_codex_missing" ||
        failure === "local_codex_incompatible" ||
        failure === "runtime" ||
        failure === "keychain" ||
        failure === "already_open" ||
        failure === "storage" ||
        failure === "workspace" ||
        failure === "input_not_admitted"
      ) {
        setNativeError(desktopError(failure));
      } else setError(errorKind(failure));
      reject(request.requestId);
      acknowledge();
      refreshChat.current();
      return;
    }

    let active = true;
    let timer: number | undefined;
    async function read(): Promise<void> {
      try {
        const receipt = await operations.acceptance(request);
        if (!active) return;
        if (
          receipt?.requestId === request.requestId &&
          (!request.conversationId ||
            receipt.conversationId === request.conversationId)
        ) {
          acknowledge({ request, state: "accepted" });
          return;
        }
      } catch {
        // Only an exact committed receipt settles an unknown result.
      }
      if (active) timer = window.setTimeout(() => void read(), 1500);
    }
    void read();
    return (): void => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [operations, pending, reject, updateSend]);

  async function send(): Promise<void> {
    if (!canSend || inputBusy.current || unsettled || !input.trim()) return;
    if (selected.length > 0 && !uploadAvailable) {
      setFileError("unavailable");
      return;
    }
    inputBusy.current = true;
    setSending(true);
    setError(undefined);
    setNativeError(undefined);
    setFileError(null);
    let request: ChatSend = {
      agentId: agent.id,
      conversationId,
      requestId: crypto.randomUUID(),
      text: input,
      files: selected,
    };
    const updateAttempt = (next: PendingChatSend): void => {
      updateSend(agent.id, (current) =>
        current?.request.requestId === request.requestId ? next : current,
      );
    };
    enqueue(request);
    floating.followLatest();
    updateSend(agent.id, () => ({ request, state: "sending" }));
    const uploadIds: string[] = [];
    try {
      if ((await call?.waitForEnd?.()) === false) {
        updateAttempt({
          request,
          failure: new Error("Voice call could not be closed"),
          state: "rejected",
        });
        return;
      }
      if (selected.length) {
        setUploadProgress({ completed: 0, total: selected.length });
        try {
          for (const file of selected) {
            const result = await files.upload(
              agent.id,
              request.conversationId,
              file,
            );
            if (
              request.conversationId &&
              request.conversationId !== result.conversationId
            ) {
              throw new Error("Upload conversation changed");
            }
            request = { ...request, conversationId: result.conversationId };
            uploadIds.push(result.uploadId);
            setUploadProgress({
              completed: uploadIds.length,
              total: selected.length,
            });
          }
        } catch (failure) {
          updateAttempt({
            request,
            failure: attachmentError(failure) ? failure : "upload",
            state: "rejected",
          });
          return;
        }
      }
      const result = await operations.send({
        agentId: agent.id,
        conversationId: request.conversationId,
        requestId: request.requestId,
        snapshot,
        text: request.text,
        uploadIds,
      });
      if (result.type === "rejected") {
        updateAttempt({ request, failure: result.error, state: "rejected" });
        return;
      }
      const { receipt } = result;
      if (
        receipt.requestId !== request.requestId ||
        (request.conversationId &&
          receipt.conversationId !== request.conversationId)
      ) {
        throw new Error("Unexpected input receipt");
      }
      updateAttempt({ request, state: "accepted" });
      floating.followLatest();
    } catch (failure) {
      updateAttempt({ request, failure, state: "unknown" });
    } finally {
      inputBusy.current = false;
      setSending(false);
      setUploadProgress(undefined);
      refreshChat.current();
    }
  }

  const draftScope = JSON.stringify([
    agent.id,
    conversationId,
    snapshot,
    native?.nativeSessionId,
  ]);
  const draftKey = (record: ConversationRecord): string =>
    `${draftScope}:${record.key}`;
  const inputKey = (entry: RetainedInputView): string =>
    JSON.stringify([draftScope, entry.id, entry.requestId]);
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
    const question = record.question;
    if (
      !nativeWritable ||
      !question ||
      !record.responder ||
      record.answer ||
      answerBusy.current.has(key) ||
      answerErrors[key]?.correctable === false
    )
      return;
    setAnswerErrors((all) => ({ ...all, [key]: undefined }));
    setDrafts((all) => {
      const base = all[key] ?? initialQuestionDraft(question);
      return base.state === "editing" || base.state === "invalid"
        ? { ...all, [key]: { ...change(base), state: "editing" } }
        : all;
    });
  }
  async function answer(
    record: ConversationRecord,
    explicit?: ConversationAnswer,
  ): Promise<void> {
    const key = draftKey(record);
    const draft = currentDraft(record);
    if (
      !nativeWritable ||
      !conversationId ||
      !native ||
      !snapshot ||
      !record.question ||
      !record.responder ||
      !draft ||
      record.answer ||
      answerBusy.current.has(key) ||
      answerErrors[key]?.correctable === false ||
      (draft.state !== "editing" && draft.state !== "invalid")
    )
      return;
    const reviewed = explicit
      ? { answer: explicit, errors: {} }
      : reviewQuestionAnswer(record.question, draft);
    const value = reviewed.answer;
    if (!value) {
      setDrafts((all) => ({
        ...all,
        [key]: { ...draft, errors: reviewed.errors },
      }));
      return;
    }
    const requestId = crypto.randomUUID();
    answerBusy.current.add(key);
    setAnswerErrors((all) => ({ ...all, [key]: undefined }));
    setDrafts((all) => ({
      ...all,
      [key]: { ...draft, errors: {}, state: "sending" },
    }));
    const scope = { agentId: agent.id, conversationId };
    const responderToken = record.responder.token;
    type Receipt = Awaited<ReturnType<typeof operations.answer>>;
    const settle = (receipt: Receipt): boolean => {
      if (
        receipt.requestId !== requestId ||
        receipt.conversationId !== scope.conversationId ||
        receipt.responderToken !== responderToken
      )
        return false;
      setDrafts((all) => ({
        ...all,
        [key]: {
          ...draft,
          answer: value,
          state: receipt.delivery === "rejected" ? "rejected" : "accepted",
          delivery:
            receipt.delivery === "possible" ? "accepted" : receipt.delivery,
        },
      }));
      return true;
    };
    try {
      const receipt = await operations.answer({
        scope,
        target: native,
        responderToken,
        requestId,
        answer: value,
      });
      if (!settle(receipt)) throw new Error("Unexpected answer receipt");
    } catch (failure) {
      const kind = errorKind(failure);
      if (kind !== "rejected") {
        const receipt = await operations
          .answerResult(scope, requestId)
          .catch(() => null);
        if (receipt && settle(receipt)) return;
      }
      const correctable = failure === "invalid_input";
      setAnswerErrors((all) => ({
        ...all,
        [key]: { requestId, error: kind, correctable },
      }));
      setDrafts((all) => ({
        ...all,
        [key]: { ...draft, state: correctable ? "invalid" : "editing" },
      }));
    } finally {
      answerBusy.current.delete(key);
      refreshChat.current();
    }
  }

  async function inputAction(
    input: RetainedInputView,
    operation: RetainedInputAction["operation"],
  ): Promise<void> {
    const current = region.inputs?.find(
      (entry) =>
        entry.id === input.id &&
        entry.requestId === input.requestId &&
        entry.conversationId === conversationId &&
        entry.observation === "failed",
    );
    if (
      !current ||
      !conversationId ||
      inputActionBusy.current ||
      !writable ||
      (operation === "retry" && !canSend) ||
      reader.read !== "ready"
    )
      return;
    const key = inputKey(current);
    inputActionBusy.current = true;
    setInputActions((all) => ({ ...all, [key]: { operation } }));
    try {
      if (operation === "retry") {
        const requestId = crypto.randomUUID();
        const receipt = await operations.retry({
          agentId: agent.id,
          conversationId,
          snapshot,
          originalInputId: current.id,
          originalRequestId: current.requestId,
          requestId,
        });
        if (
          receipt.requestId !== requestId ||
          receipt.conversationId !== conversationId
        )
          throw new Error("Unexpected retry receipt");
        floating.followLatest();
      } else {
        await operations.delete(
          { agentId: agent.id, conversationId, snapshotId: snapshot },
          current.requestId,
          current.id,
        );
      }
      reader.removeInput(current.id, current.conversationId, snapshot);
      setInputActions((all) => ({ ...all, [key]: undefined }));
    } catch (failure) {
      setInputActions((all) => ({
        ...all,
        [key]: { operation, error: errorKind(failure) },
      }));
    } finally {
      inputActionBusy.current = false;
      refreshChat.current();
    }
  }

  const stopKey = JSON.stringify([
    conversationId,
    native?.snapshotId,
    native?.nativeSessionId,
    workId,
  ]);
  const currentStop =
    stop?.conversationId === conversationId &&
    stop?.workId === workId &&
    stop?.snapshotId === native?.snapshotId
      ? stop
      : undefined;
  const retainedStop =
    currentStop && region.stop?.requestId === currentStop.requestId
      ? region.stop
      : undefined;
  const stopState = retainedStop?.observation ?? currentStop?.state ?? "idle";
  async function stopWork(): Promise<void> {
    if (
      !effectReady ||
      !conversationId ||
      !native ||
      !workId ||
      stopAttempts.current.has(stopKey)
    )
      return;
    const reference = {
      conversationId,
      workId,
      snapshotId: native.snapshotId,
      requestId: crypto.randomUUID(),
    };
    stopAttempts.current.add(stopKey);
    setStop({ ...reference, state: "submitting" });
    try {
      const receipt = await operations.stop({
        scope: { agentId: agent.id, conversationId },
        target: native,
        workId,
        requestId: reference.requestId,
      });
      if (
        receipt.requestId !== reference.requestId ||
        receipt.conversationId !== conversationId ||
        receipt.workId !== workId ||
        receipt.target.snapshotId !== native.snapshotId ||
        receipt.target.nativeSessionId !== native.nativeSessionId
      ) {
        throw new Error("Unexpected Stop receipt");
      }
      setStop({ ...reference, state: receipt.observation });
    } catch (failure) {
      setStop({ ...reference, state: "idle", error: errorKind(failure) });
    } finally {
      refreshChat.current();
    }
  }

  const interrupted = region.inputs?.find(
    (entry) => entry.needsExecution && entry.conversationId === conversationId,
  );
  async function resume(): Promise<void> {
    if (
      !operations.resume ||
      !interrupted ||
      resuming ||
      reader.read !== "ready"
    )
      return;
    setResuming(true);
    try {
      await operations.resume(agent.id, interrupted);
    } catch (failure) {
      setError(errorKind(failure));
    } finally {
      refreshChat.current();
      setResuming(false);
    }
  }
  const controls: ConversationControls = {
    submissions,
    region,
    read: reader.read,
    olderRead: reader.olderRead,
    readingOlder: reader.readingOlder,
    paginationReset: reader.paginationReset,
    stop: stopState,
    stopError: retainedStop ? undefined : currentStop?.error,
    drafts: Object.fromEntries(
      region.records.flatMap((record) => {
        const value = currentDraft(record);
        return value ? [[record.key, value]] : [];
      }),
    ),
    answerErrors: Object.fromEntries(
      region.records.map((record) => [
        record.key,
        answerErrors[draftKey(record)],
      ]),
    ),
    inputActions: Object.fromEntries(
      (region.inputs ?? []).map((entry) => [
        entry.requestId,
        inputActions[inputKey(entry)],
      ]),
    ),
    inputDeletable: reader.read === "ready",
    inputRetryDisabled: !canSend,
    onRetryInput: (entry) => void inputAction(entry, "retry"),
    onDeleteInput: (entry) => void inputAction(entry, "delete"),
    onRead: reader.refresh,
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
      setHistory({ initial: recent.region, key: record?.key ?? null });
    },
    onQuestionOption: (record, optionId) =>
      changeDraft(record, (draft) => ({ ...draft, optionId, errors: {} })),
    onQuestionField: (record, name, value) =>
      changeDraft(record, (draft) => {
        const fields = { ...draft.fields };
        if (value === null) delete fields[name];
        else fields[name] = value;
        return { ...draft, fields, errors: {} };
      }),
    onAnswer: (record, value) => void answer(record, value),
  };
  const activeQuestion = region.records.some(
    (record) => record.kind === "request" && record.responder && !record.answer,
  );
  const stopInProgress = stopState !== "idle" && stopState !== "rejected";
  const waiting =
    reader.currentActivity && (header.waitingForInput || activeQuestion);
  const localThinking =
    reader.currentActivity &&
    header.foreground === "working" &&
    !waiting &&
    !stopInProgress;
  const activityEvidence = {
    activity,
    foreground: header.foreground,
    refreshing: reader.read !== "ready" || !reader.currentActivity,
    showIssue: reader.read === "ready" && reader.currentActivity,
    activityLabel: (value: Parameters<typeof activityStatus>[1]): string =>
      activityStatus(copy, value),
    codexLaunchFailure: header.codexLaunchFailure,
    progress: reader.currentActivity ? header.progress : undefined,
    progressLabel: (value: Parameters<typeof chatProgressStatus>[1]): string =>
      chatProgressStatus(copy, value),
    waitingForInput: waiting,
    withdrawing: stopInProgress,
  };
  const status = header.workspaceMaintenance
    ? { label: powerCopy.workspaceMaintenance, refreshing: false }
    : scope
      ? computer
        ? chatStatus({
            ...activityEvidence,
            computer,
            computerCopy: powerCopy,
            read: reader.read,
            stale:
              remote.stale ||
              remote.pending ||
              (computer.kind === "cloud" && !reader.currentActivity),
          })
        : { label: "", refreshing: true }
      : conversationStatus(activityEvidence);
  const thinking = scope
    ? Boolean(
        computer &&
        !waiting &&
        chatThinking({
          computer,
          header,
          records: region.records,
          read: reader.read,
          stale: remote.stale || remote.pending || !reader.currentActivity,
          authorized: true,
          stop: stopState,
        }),
      )
    : localThinking;
  const prepareIssue =
    prepareError && (!native || header.foreground === "unavailable")
      ? prepareError
      : undefined;
  const attachmentConversation = transcript ?? conversationId;
  const attachmentPower = scope
    ? computerAttachmentPower(computer, remote.stale)
    : uploadAvailable
      ? "running"
      : "unavailable";
  const startComputer =
    computer &&
    !remote.stale &&
    !remote.pending &&
    computer.actions.some((item) => item.action === "start" && item.available)
      ? (): void => remote.actions.select("start", computer.requestId)
      : undefined;
  const openDetails = (event: MouseEvent<HTMLAnchorElement>): void => {
    event.preventDefault();
    onDetails();
  };
  function openExternal(event: MouseEvent<HTMLDivElement>): void {
    if (event.defaultPrevented || !(event.target instanceof Element)) return;
    const link = event.target.closest<HTMLAnchorElement>('a[target="_blank"]');
    if (!link) return;
    event.preventDefault();
    const href = link.getAttribute("href");
    if (href && /^(https?:|mailto:)/i.test(href)) {
      void operations.openExternal(href).catch(() => setError("server"));
    }
  }
  return (
    <div onClick={openExternal} style={{ display: "contents" }}>
      <Chat
        voice={
          voice && {
            ...voice,
            microphonePermissionHelp: copy.voice.macMicrophoneHelp,
          }
        }
        agent={{ ...agent, profileImage: { assetKey: agent.imageAssetKey } }}
        copy={copy}
        locale={locale}
        notifications={notifications}
        basePath=""
        detailLink={{ href: `#${agent.handle}`, onClick: openDetails }}
        attachmentAccess={
          attachmentConversation
            ? {
                conversationId: attachmentConversation,
                native: attachmentAccess,
                locale,
                power: attachmentPower,
                start: startComputer,
              }
            : undefined
        }
        taskSheet={{
          client: tasks,
          route: taskRoute,
          navigate: navigateTask,
          update: taskUpdates,
          timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
          formatError: scope ? connectionError : desktopError,
          rejected: (error) =>
            [
              "conflict",
              "invalid_input",
              "not_found",
              "access_denied",
            ].includes(connectionErrorKind(error)),
          openChat: (context) => {
            if (context?.history) {
              navigateTask({ page: "preview" });
              controls.onHistory();
              return;
            }
            setTaskReport(context?.reportId);
            navigateTask({ page: "preview" });
            setOpened(false);
          },
        }}
        settingsPages={settingsPages}
        activityControls={
          computer ? (
            <ComputerControls
              computer={computer}
              copy={powerCopy}
              detailCopy={computerDetailCopy(locale)}
              stale={remote.stale}
              pending={remote.pending}
              detailsOpened={computerDetails}
              onOpenDetails={() => {
                captureNestedOpener();
                setComputerDetails(true);
              }}
              onCloseDetails={() => setComputerDetails(false)}
              onDetailsExit={focus.nestedClosed}
              onAction={(action) => {
                if (action !== "start") captureNestedOpener();
                remote.actions.select(action, computer.requestId);
              }}
              onRefresh={remote.refresh}
              formatTime={(value) =>
                new Intl.DateTimeFormat(locale, {
                  dateStyle: "medium",
                  timeStyle: "short",
                }).format(value)
              }
            />
          ) : null
        }
        activityNotice={
          <>
            {remote.failure && !confirmation ? (
              <Alert color="red" role="alert">
                {remote.failure}
              </Alert>
            ) : null}
            {nativeNotification.replies.length > 0 && (
              <Stack gap="sm" aria-label={notificationCopy.heading}>
                <Text fw={600}>{notificationCopy.heading}</Text>
                {nativeNotification.replies.map(
                  ({ target, text }) =>
                    target.replyId && (
                      <Stack key={target.replyId} gap="xs">
                        <Text lineClamp={3}>{text}</Text>
                        <Group gap="xs">
                          <Button
                            size="compact-sm"
                            variant="light"
                            disabled={!canSend || nativeNotification.busy}
                            onClick={() =>
                              setReplyToResend(target.replyId ?? undefined)
                            }
                          >
                            {notificationCopy.retry}
                          </Button>
                          <Button
                            size="compact-sm"
                            variant="default"
                            disabled={nativeNotification.busy}
                            onClick={() =>
                              target.replyId &&
                              nativeNotification.discard(target.replyId)
                            }
                          >
                            {notificationCopy.discard}
                          </Button>
                        </Group>
                      </Stack>
                    ),
                )}
              </Stack>
            )}
          </>
        }
        activityOverlay={
          <>
            <ConfirmationDialog
              opened={replyToResend !== undefined}
              title={notificationCopy.retry}
              message={notificationCopy.duplicate}
              confirmLabel={notificationCopy.retry}
              cancelLabel={notificationCopy.cancel}
              onConfirm={() => {
                const id = replyToResend;
                setReplyToResend(undefined);
                if (id) void nativeNotification.send(id);
              }}
              onCancel={() => setReplyToResend(undefined)}
            />
            {scope ? (
              <ConfirmationDialog
                opened={confirmation !== null}
                title={
                  confirmation
                    ? powerCopy[confirmation.action]
                    : powerCopy.confirm
                }
                message={
                  confirmation?.action === "retryPreparation"
                    ? powerCopy.retryPreparationWarning
                    : powerCopy.stopWarning
                }
                confirmLabel={powerCopy.confirm}
                cancelLabel={powerCopy.cancel}
                onConfirm={remote.actions.confirm}
                onCancel={remote.actions.cancel}
                onExitTransitionEnd={focus.nestedClosed}
                state={
                  remote.pending
                    ? { type: "PENDING" }
                    : remote.failure
                      ? { type: "ERROR", message: remote.failure }
                      : { type: "READY" }
                }
              />
            ) : null}
          </>
        }
        modelSelection={modelSelection}
        conversation={controls}
        messages={{
          region: messages.region,
          read: messages.read,
          olderRead: messages.olderRead,
          readingOlder: messages.readingOlder,
          paginationReset: messages.paginationReset,
          onRead: messages.refresh,
          onOlder: () => {
            floating.preserveHistory();
            messages.older();
          },
          onLatest: () => {
            messages.latest();
            floating.followLatest(true);
          },
        }}
        recentRecords={recent.region}
        recentRead={recent.read}
        onReadRecent={recent.refresh}
        input={unsettled ? "" : input}
        files={{
          selected,
          uploadProgress,
          selecting: writable && !sending && !unsettled,
          error:
            fileError === "unavailable" && uploadAvailable ? null : fileError,
          openPicker: () => {
            if (inputBusy.current || unsettled || !writable) return false;
            setFileError(uploadAvailable ? null : "unavailable");
            return uploadAvailable;
          },
          add: (files) => {
            if (inputBusy.current || unsettled || files.length === 0) return;
            if (!uploadAvailable) {
              setFileError("unavailable");
              return;
            }
            if (selected.length + files.length > 16) {
              setFileError("count");
              return;
            }
            setSelected([...selected, ...files]);
            setFileError(null);
          },
          remove: (index) => {
            if (inputBusy.current || unsettled) return;
            setSelected(selected.filter((_, position) => position !== index));
            setFileError(null);
          },
        }}
        enqueuePending={enqueuePending}
        onSetAside={
          pending?.state === "unknown"
            ? (): void => {
                const { request } = pending;
                setInput((value) => (value === request.text ? "" : value));
                setSelected((value) => (value === request.files ? [] : value));
                updateSend(request.agentId, (current) =>
                  current?.request.requestId === request.requestId
                    ? undefined
                    : current,
                );
              }
            : undefined
        }
        inputError={
          nativeError ??
          (error ? requestErrorLabel(copy, error) : undefined) ??
          (nativeNotification.issue
            ? notificationCopy[nativeNotification.issue]
            : undefined)
        }
        statusAction={
          attachmentPower === "stopped" ? (
            <Button
              variant="subtle"
              size="compact-sm"
              onClick={startComputer}
              disabled={!startComputer}
            >
              {powerCopy.start}
            </Button>
          ) : interrupted && operations.resume ? (
            <Button
              variant="subtle"
              size="compact-sm"
              loading={resuming}
              onClick={() => void resume()}
            >
              {locale.startsWith("ko")
                ? "대화 계속하기"
                : "Resume conversation"}
            </Button>
          ) : prepareIssue ? (
            <Button
              variant="subtle"
              size="compact-sm"
              onClick={() => {
                setPrepareError(undefined);
                setPrepareAttempt((value) => value + 1);
              }}
            >
              {copy.retry}
            </Button>
          ) : undefined
        }
        activity={reader.read === "error" ? "unavailable" : activity}
        thinking={thinking}
        writable={writable}
        nativeWritable={nativeWritable}
        stoppable={effectReady && Boolean(workId && native)}
        stopDisabled={stopAttempts.current.has(stopKey)}
        sendable={canSend && !sending && !unsettled && Boolean(input.trim())}
        status={status.label}
        statusWorking={status.working}
        statusLoading={status.refreshing || pending?.state === "unknown"}
        activityError={
          status.issue
            ? {
                title: status.label,
                description:
                  status.issue === "authenticationRequired"
                    ? copy.authenticationRequiredDetail
                    : status.issue === "executableMissing"
                      ? copy.codexExecutableMissingDetail
                      : copy.codexSpawnFailedDetail,
              }
            : prepareIssue
              ? {
                  title: activityStatus(copy, "startFailed"),
                  description: prepareIssue,
                }
              : undefined
        }
        opened={opened}
        historyOpened={Boolean(history)}
        historyContent={
          history ? (
            <DesktopHistory
              initial={history.initial}
              focus={history.key}
              agentName={agent.name}
              copy={copy}
              readRegion={readRegion}
            />
          ) : null
        }
        onCloseHistory={() => {
          setHistory(undefined);
          setOpened(true);
        }}
        onOpen={() => setOpened(true)}
        onClose={() => {
          if (!modelSelection.busy) {
            modelSelection.leave();
            navigateTask({ page: "preview" });
            settingsPages.onPageChange(null);
            setOpened(false);
          }
        }}
        onInput={(value) => {
          setInput(value);
          setNativeError(undefined);
          setError(undefined);
          nativeNotification.clearIssue();
        }}
        onSend={() => void send()}
        onStop={() => void stopWork()}
        floating={floating}
        focus={focus}
        nestedActivityOpen={computerDetails || confirmation !== null}
      />
    </div>
  );
}
