import { ConversationHistory } from "@chapchoo/chat/components/ConversationHistory";
import { InstructionEvidenceContent } from "@chapchoo/chat/components/InstructionEvidence";
import { useFloatingChat } from "@chapchoo/chat/containers/useFloatingChat";
import { useHistoryScroll } from "@chapchoo/chat/containers/useHistoryScroll";
import { useComposerVoice } from "@chapchoo/chat/containers/useVoiceCall";
import {
  activityStatus,
  chatCopy,
  chatProgressStatus,
} from "@chapchoo/chat/copy";
import { instructionEvidenceCopy } from "@chapchoo/chat/instructionEvidenceCopy";
import { modelSelectionCopy } from "@chapchoo/chat/modelSelectionCopy";
import { supplyCopy } from "@chapchoo/chat/supplyCopy";
import { computerCopy } from "@chapchoo/web-core/computer-messages";
import { conversationActivity } from "@chapchoo/web-core/conversation-activity";
import { useState } from "react";
import { fixtureCatalogue } from "@/shared/authentications/connectionFixture";
import { AgentNavigation } from "@/shared/navigation/AgentNavigation";
import { useComputerActions } from "../../containers/useComputerActions";
import { creationCopy } from "../../creationCopy";
import { computerDetailCopy } from "../../detailCopy";
import { chatStatus, chatThinking } from "../chatStatus";
import { useChatFocus } from "../containers/useChatFocus";
import { useChatNavigation } from "../containers/useChatNavigation";
import { Chat } from "./Chat";
import { conversationReviewRecords } from "./conversationReviewFixture";
import { conversationReviewRecords as presentationRecords } from "./recordPresentationFixture";
import { SupplySheetPreview } from "./SupplySheetPreview";
import { emptyTaskFixture, taskFixture } from "./taskFixture";
import type { AgentsProps, InitialAgents } from "../../types";
import type {
  ChatProps,
  ChatSettingsPage,
  ConversationControls,
} from "../types";
import type { ModelSelectionControls } from "./ModelSelection";
import type { TaskRoute } from "@chapchoo/chat/AgentTasks";
import type { ChatCopy } from "@chapchoo/chat/copy";
import type { AgentView } from "@chapchoo/web-core/computer";
import type { ConversationMessage } from "@chapchoo/web-core/conversation-message-types";
import type {
  ConversationRecord,
  ConversationRegion,
  HarnessSupplyChoice,
} from "@chapchoo/web-core/conversation-types";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import type { ReactElement } from "react";
function fixtureMessage(
  kind: "user" | "assistant",
  nativeId: string,
  text: string,
  ordinal: bigint,
): ConversationRecord {
  return {
    key: `${kind}:${nativeId}`,
    kind,
    nativeId,
    anchor: { ordinal, index: 0n },
    updatedOrdinal: ordinal,
    content: [{ type: "text", text }],
    locations: [],
  };
}

type FixtureProps = {
  mode:
    | "connected"
    | "sending"
    | "readerError"
    | "textPlan"
    | "stopped"
    | "disconnected"
    | "unknown"
    | "stale"
    | "staleStopped"
    | "signedOut"
    | "startError"
    | "nativeFailed"
    | "authenticationRequired"
    | "nativeStarting"
    | "notStarted"
    | "review"
    | "presentation"
    | "pagination"
    | "unread"
    | "idle"
    | "indicatorMotion"
    | "pendingInput"
    | "inputError"
    | "queueError"
    | "queueWaiting"
    | "queuePages"
    | "inputRecorded"
    | "computerStarting"
    | "computerStopping"
    | "computerRestarting"
    | "statusRefreshing"
    | "empty";
  locale: string;
  name: string;
  initialActivityOpened?: boolean;
  tasks?: "preview" | "empty" | "list" | "detail";
  initialRecentError?: boolean;
  initialModelReadFailed?: boolean;
  underfilled?: boolean;
  reviewComputerPlacement?: boolean;
  densityStudy?: boolean;
  simulateStart?: boolean;
  attachmentPicker?: "enabled" | "disabled" | "unavailable";
  voice?: Pick<NonNullable<ChatProps["voice"]>, "phase" | "elapsed" | "error">;
};

function StaticHistory({
  records,
  copy,
  name,
  focus,
}: {
  records: ConversationRecord[];
  copy: ChatCopy;
  name: string;
  focus: string | null;
}): ReactElement {
  const scroll = useHistoryScroll(focus);
  const controls: ConversationControls = {
    region: {
      header: {
        agentId: "agent",
        conversationId: "conversation",
        state: "ready",
        foreground: "working",
      },
      records,
      renderedAt: 1,
    },
    read: "ready",
    readingOlder: false,
    drafts: {},
    stop: "idle",
    onRead: () => {},
    onOlder: () => {},
    onLatest: scroll.followLatest,
    onHistory: () => {},
    onQuestionOption: () => {},
    onQuestionField: () => {},
    onAnswer: () => {},
  };
  return (
    <ConversationHistory
      controls={controls}
      scroll={scroll}
      copy={copy}
      agentName={name}
    />
  );
}
function Fixture({
  mode: initialMode,
  locale,
  name,
  initialActivityOpened = false,
  tasks,
  initialRecentError = false,
  initialModelReadFailed = false,
  underfilled = false,
  reviewComputerPlacement = false,
  densityStudy = false,
  simulateStart = false,
  attachmentPicker,
  voice: initialVoice,
}: FixtureProps): ReactElement {
  const [voice, setVoice] = useState(initialVoice);
  const [startAccepted, setStartAccepted] = useState(false);
  const [selectedFiles, setSelectedFiles] = useState<File[]>([]);
  const [attachmentUnavailable, setAttachmentUnavailable] = useState(false);
  const mode = startAccepted ? "computerStarting" : initialMode;
  const [settingsPage, setSettingsPage] = useState<ChatSettingsPage | null>(
    null,
  );
  const [previewSavedSupply, setPreviewSavedSupply] =
    useState<HarnessSupplyChoice>({ type: "managed" });
  const [recentError, setRecentError] = useState(initialRecentError);
  const stopped =
    mode === "stopped" || mode === "startError" || mode === "staleStopped";
  const stale = mode === "stale" || mode === "staleStopped";
  const agent: AgentView = {
    id: "agent",
    teamId: "team",
    name,
    handle: "corgi",
    profileImage: reviewComputerPlacement
      ? { id: "retriever", assetKey: "01-retriever" }
      : { id: "corgi", assetKey: "03-corgi" },
    paletteKey: reviewComputerPlacement ? "butter" : "teal",
    authentication: null,
    computer: {
      kind: "cloud",
      operation:
        mode === "computerRestarting"
          ? "restart"
          : mode === "computerStopping"
            ? "stop"
            : "start",
      intent: mode === "computerStopping" ? "stopped" : "running",
      requestId: "request",
      power: stopped
        ? "stopped"
        : mode === "unknown" ||
            mode.startsWith("computer") ||
            mode === "statusRefreshing"
          ? "unknown"
          : "running",
      lastKnownPower: "running",
      phase:
        mode === "computerStarting"
          ? "accepted"
          : mode === "computerStopping" || mode === "computerRestarting"
            ? "retiring"
            : "completed",
      management: "connected",
      connector:
        mode === "disconnected" || mode === "statusRefreshing"
          ? "disconnected"
          : "connected",
      saved: "verified",
      observedAt: 1793854800000,
      actions: [
        {
          action: "start",
          available: stopped,
          reason: stopped ? null : "requiresStopped",
        },
        {
          action: "stop",
          available: !stopped,
          reason: stopped ? "requiresRunning" : null,
        },
        { action: "restart", available: !stopped, reason: null },
      ],
      forceRemoveAvailable: false,
      startDelayed: false,
      preparationRetryAvailable: false,
    },
  };
  const initial: InitialAgents = {
    type: "detail",
    authenticationSnapshots: [fixtureCatalogue],
    agent,
    renderedAt: 1793854800000,
    identity: "owner@example.invalid",
    teamId: "team",
    teamHandle: "my",
  };
  const [input, setInput] = useState(
    mode === "inputError" ? "두 저장소의 작업 현황을 정리해줘." : "",
  );
  const [records, setRecords] = useState<ConversationRecord[]>(
    densityStudy
      ? [
          fixtureMessage(
            "user",
            "density-user",
            "서울에서 조용히 오후를 보낼 만한 곳을 추천해줘.",
            1n,
          ),
          fixtureMessage(
            "assistant",
            "density-answer",
            "오후에 두 곳만 골라 여유 있게 들르는 게 좋아요. 이동 시간을 줄이고 싶다면 같은 동네에서 산책과 휴식을 이어갈 수 있는 코스를 추천해요.\n\n**먼저 서울숲을 한 바퀴 걸어보세요.** 사람이 많은 입구에서 조금만 벗어나면 나무가 많은 길이 나와요. 한 시간 정도면 서두르지 않고 둘러볼 수 있어요.\n\n산책을 마치면 성수역 쪽으로 걸어가서 작은 카페에서 쉬어 보세요. 주말이라면 자리가 있는 곳을 한두 군데 더 골라두면 편해요. [서울숲 안내](https://example.invalid)\n\n비가 오는 날에는 산책 대신 근처 전시를 보고, 이동은 한 번만 하는 쪽이 더 편해요.",
            2n,
          ),
          fixtureMessage(
            "user",
            "density-followup",
            "비가 오면 전시 위주로 바꿔줘. 저녁 전에는 돌아올 거야.",
            3n,
          ),
          fixtureMessage(
            "assistant",
            "density-followup-answer",
            "그럼 **전시 한 곳과 카페 한 곳**만 잡는 게 좋아요. 전시를 2시쯤 시작하고, 4시쯤 근처에서 쉬었다가 돌아오는 일정이면 저녁 전까지 여유가 있어요.\n\n방문하기 전에 휴관일과 마지막 입장 시간만 확인해 두세요.",
            4n,
          ),
        ]
      : [
            "pendingInput",
            "inputError",
            "queueError",
            "queueWaiting",
            "inputRecorded",
            "computerStarting",
            "computerStopping",
            "computerRestarting",
            "statusRefreshing",
          ].includes(mode)
        ? [
            fixtureMessage(
              "user",
              "visual-user",
              "안녕, 지금 대화할 수 있어?",
              1n,
            ),
            fixtureMessage(
              "assistant",
              "visual-assistant",
              "네, 준비됐어요. 무엇을 도와드릴까요?",
              2n,
            ),
            ...(mode === "inputRecorded"
              ? [
                  fixtureMessage(
                    "user",
                    "visual-recorded",
                    "두 저장소의 작업 현황을 정리해줘.",
                    3n,
                  ),
                ]
              : []),
          ]
        : mode === "review" || mode === "presentation" || mode === "pagination"
          ? mode === "presentation"
            ? presentationRecords
            : mode === "pagination"
              ? Array.from({ length: underfilled ? 1 : 30 }, (_, index) =>
                  fixtureMessage(
                    "assistant",
                    `page-${index + (underfilled ? 40 : 11)}`,
                    `Message ${index + (underfilled ? 40 : 11)}`,
                    BigInt(index + (underfilled ? 40 : 11)),
                  ),
                )
              : conversationReviewRecords
          : mode === "empty" || mode === "idle" || mode === "queuePages"
            ? []
            : [
                fixtureMessage(
                  "user",
                  "user-one",
                  "  Plan a quiet afternoon in Seoul.  ",
                  1n,
                ),
                fixtureMessage(
                  "assistant",
                  "assistant-one",
                  "Let's leave some room to explore.\n\n**First**, a walk through the park.\n\n" +
                    "A complete retained paragraph for the reading-position fixture.\n\n".repeat(
                      24,
                    ),
                  2n,
                ),
                fixtureMessage(
                  "assistant",
                  "assistant-two",
                  "I am checking the opening hours.",
                  3n,
                ),
              ],
  );
  const [older, setOlder] = useState(mode === "pagination");
  const [pageStart, setPageStart] = useState(underfilled ? 40 : 11);
  const [taskRoute, navigateTask] = useState<TaskRoute>(
    tasks === "detail"
      ? { page: "detail", id: "trip", from: "list" }
      : { page: tasks === "list" ? "list" : "preview" },
  );
  const [opened, setOpened] = useState(initialActivityOpened);
  const [picker, setPicker] = useState<"model" | "permission">();
  const models = [
    { id: "terra", label: "GPT-6.1 Terra", capabilities: void 0 },
    { id: "astra", label: "GPT-6.1 Astra", capabilities: void 0 },
    { id: "sol", label: "GPT-6.1 Sol", capabilities: void 0 },
  ];
  const [savedModel, setSavedModel] = useState("terra");
  const [draftModel, setDraftModel] = useState(savedModel);
  const [savedPermission, setSavedPermission] = useState<1 | 2 | 3>(1);
  const [draftPermission, setDraftPermission] = useState(savedPermission);
  const [modelReadFailed, setModelReadFailed] = useState(
    initialModelReadFailed,
  );
  const modelCopy = modelSelectionCopy(locale);
  const permissions = {
    1: modelCopy.approveForMe,
    2: modelCopy.fullAccess,
    3: modelCopy.askForApproval,
  };
  const selection: ModelSelectionControls = {
    copy: modelCopy,
    editing: picker !== void 0,
    editKind: picker,
    canEdit: !modelReadFailed,
    canEditPermission: !modelReadFailed,
    draft: draftModel,
    choices: models,
    current: models.find((item) => item.id === savedModel),
    recovery: null,
    busy: false,
    locked: false,
    saving: { state: "idle" },
    saveError: void 0,
    readFailed: modelReadFailed,
    error: modelReadFailed,
    loading: false,
    canSave:
      picker === "permission"
        ? draftPermission !== savedPermission
        : draftModel !== savedModel,
    tuning: {},
    effortChoices: [],
    speedChoices: [],
    permissionChoices: Object.entries(permissions).map(([id, label]) => ({
      id,
      label,
    })),
    permissionLabel: permissions[savedPermission],
    permissionValue: draftPermission,
    edit: () => {
      setDraftModel(savedModel);
      setPicker("model");
    },
    editPermission: () => {
      setDraftPermission(savedPermission);
      setPicker("permission");
    },
    recover: () => {},
    leave: () => setPicker(void 0),
    choose: setDraftModel,
    chooseEffort: () => {},
    chooseSpeed: () => {},
    choosePermission: (id) => {
      const choice = Number(id);
      if (choice === 1 || choice === 2 || choice === 3) {
        setDraftPermission(choice);
      }
    },
    save: () => {
      if (picker === "model") {
        setSavedModel(draftModel);
      } else if (picker === "permission") {
        setSavedPermission(draftPermission);
      }
      setPicker(void 0);
    },
    refresh: () => setModelReadFailed(false),
  };
  const [historyOpened, setHistoryOpened] = useState(false);
  const [historyFocus, setHistoryFocus] = useState<string | null>(null);
  const chatNavigation = useChatNavigation();
  const [detailsOpened, setDetailsOpened] = useState(false);
  const [activity, setActivity] = useState<"working" | "idle">(
    mode === "idle" ||
      mode === "indicatorMotion" ||
      mode === "inputError" ||
      mode === "queueError" ||
      mode === "queueWaiting"
      ? "idle"
      : "working",
  );
  const [workStop, setWorkStop] = useState<"idle" | "published">("idle");
  const [computerProgress, setComputerProgress] = useState(false);
  const [waitingForInput, setWaitingForInput] = useState(false);
  const [failedDeleted, setFailedDeleted] = useState(false);
  const [retrySubmitted, setRetrySubmitted] = useState(false);
  const [nativeRecorded, setNativeRecorded] = useState(false);
  const [queueStart, setQueueStart] = useState(6);
  // Static accepted receipts for this UI fixture, distinct from captured records.
  const messages: ConversationMessage[] = (
    [
      "nativeFailed",
      "authenticationRequired",
      "nativeStarting",
      "notStarted",
    ].includes(mode)
      ? []
      : records
  )
    .filter((record) => record.kind === "user" || record.kind === "assistant")
    .map((record) => ({
      id: `receipt-${record.key}`,
      role: record.kind === "user" ? "user" : "agent",
      order: record.anchor.ordinal,
      receivedAt: 1n,
      text: record.content
        .flatMap((part) => (part.type === "text" ? [part.text] : []))
        .join("\n"),
    }));
  const floating = useFloatingChat(agent.id, true, messages, {
    source: "conversation/snapshot",
    tail:
      records.filter((record) => record.kind === "request").at(-1)?.anchor ??
      null,
  });
  const copy = chatCopy(locale);
  const composerVoice = useComposerVoice(
    voice && {
      ...voice,
      dismissError: () => setVoice({ phase: "idle" }),
      start: () => setVoice({ phase: "connecting" }),
      toggleMute: () => {},
      end: () => setVoice({ phase: "idle" }),
    },
    input,
    selectedFiles,
    false,
  );
  const c = computerCopy(locale);
  const nativeWritable =
    mode === "inputError" ||
    mode === "queueError" ||
    mode === "queueWaiting" ||
    mode === "queuePages" ||
    mode === "pendingInput" ||
    mode === "inputRecorded" ||
    mode === "unread" ||
    mode === "connected" ||
    mode === "review" ||
    mode === "idle" ||
    mode === "empty" ||
    mode === "textPlan" ||
    mode === "nativeFailed" ||
    mode === "notStarted" ||
    mode === "nativeStarting";
  const writable = mode !== "signedOut";
  const actions = useComputerActions({
    pending: false,
    submit: (action) => {
      if (simulateStart && action === "start") {
        setStartAccepted(true);
      }
    },
    reset: () => {},
  });
  const product: AgentsProps = {
    authenticationControl: null,
    initial,
    data: initial,
    basePath: "",
    access: mode === "signedOut" ? "signedOut" : "authorized",
    copy: c,
    profileCopy: creationCopy(locale),
    detailCopy: computerDetailCopy(locale),
    detailsOpened,
    onOpenDetails: () => setDetailsOpened(true),
    onCloseDetails: () => setDetailsOpened(false),
    mobile: false,
    editor: { type: "closed" },
    images: { items: [], nextAfter: null },
    imageAfter: null,
    imagesUnavailable: false,
    onEditProfile: () => {},
    onProfileName: () => {},
    onProfileImage: () => {},
    onProfilePalette: () => {},
    onRandomProfilePalette: () => {},
    onImagePage: () => {},
    onSaveProfile: () => {},
    onCancelProfile: () => {},
    stale,
    pending: false,
    error: mode === "startError" ? copy.connectionError : null,
    failedAction: mode === "startError" ? "start" : void 0,
    confirmation: actions.confirmation?.action ?? null,
    onAction: (action) => actions.select(action, agent.computer.requestId),
    onConfirm: actions.confirm,
    onCancel: actions.cancel,
    onRefresh: () => {},
    onLogout: () => {},
    formatTime: () => "13:10",
  };
  const controlled = useChatFocus(product);
  const startup = [
    "nativeFailed",
    "authenticationRequired",
    "nativeStarting",
    "notStarted",
  ].includes(mode);
  const startupRegion: ConversationRegion = {
    header: {
      agentId: agent.id,
      conversationId: "conversation",
      state: "notStarted",
      foreground: "unavailable",
      startup: mode === "nativeStarting" ? { type: "preparing" } : void 0,
      savedAuthenticationId:
        mode === "authenticationRequired" ? void 0 : "saved-auth",
    },
    records: [],
    inputs:
      mode === "nativeFailed" && !failedDeleted
        ? [
            {
              id: retrySubmitted ? "retry-input" : "failed-input",
              requestId: retrySubmitted ? "retry-request" : "request",
              conversationId: "conversation",
              acceptedAt: 1n,
              text: "안녕하세요",
              observation: retrySubmitted ? "accepted" : "failed",
              preparation: retrySubmitted
                ? void 0
                : { type: "failed", reason: "nativeRejected" },
            },
          ]
        : [],
    latestInput:
      mode === "nativeFailed" && !failedDeleted
        ? {
            requestId: retrySubmitted ? "retry-request" : "request",
            observation: retrySubmitted ? "accepted" : "failed",
            preparation: retrySubmitted
              ? void 0
              : { type: "failed", reason: "nativeRejected" },
          }
        : mode === "nativeStarting"
          ? {
              requestId: "request",
              observation: "preparing",
              preparation: { type: "preparing" },
            }
          : void 0,
    renderedAt: initial.renderedAt,
  };
  const displayedActivity = startup
    ? conversationActivity(startupRegion.header)
    : activity;
  const presentation = chatStatus({
    computer: agent.computer,
    activity: mode === "readerError" ? "unavailable" : displayedActivity,
    foreground: startup ? startupRegion.header.foreground : activity,
    read: mode === "readerError" ? "error" : "ready",
    stale,
    codexLaunchFailure:
      mode === "nativeFailed" && !failedDeleted && !retrySubmitted
        ? "executableMissing"
        : void 0,
    computerCopy: c,
    activityLabel: (value) => activityStatus(copy, value),
    progress:
      activity === "working"
        ? { kind: computerProgress ? "computer" : "thinking" }
        : void 0,
    progressLabel: (value) => chatProgressStatus(copy, value),
    waitingForInput: activity === "working" && waitingForInput,
  });
  function readOlderMessages(): void {
    floating.preserveHistory();
    const start = Math.max(1, pageStart - 10);
    setRecords((current) => [
      ...Array.from({ length: pageStart - start }, (_, index) =>
        fixtureMessage(
          "assistant",
          `page-${index + start}`,
          `Message ${index + start}`,
          BigInt(index + start),
        ),
      ),
      ...current,
    ]);
    setPageStart(start);
    setOlder(start > 1);
  }
  return (
    <>
      <Chat
        taskSheet={
          tasks
            ? {
                client: tasks === "empty" ? emptyTaskFixture : taskFixture,
                route: taskRoute,
                navigate: navigateTask,
                timeZone: "Asia/Seoul",
                openChat: () => setOpened(false),
              }
            : void 0
        }
        voice={composerVoice}
        settingsPages={{
          page: settingsPage,
          onPageChange: setSettingsPage,
          backLabel: modelSelectionCopy(locale).back,
          supply: {
            title: supplyCopy(locale).title,
            content: (
              <SupplySheetPreview
                locale={locale}
                saved={previewSavedSupply}
                onSave={setPreviewSavedSupply}
              />
            ),
          },
          prompt: {
            title: copy.systemPrompt,
            content: (
              <InstructionEvidenceContent
                copy={instructionEvidenceCopy(locale)}
                prompt={{
                  agentId: "agent",
                  conversationId: "conversation",
                  operationId: "operation",
                  executionId: "execution",
                  createdAt: 1000,
                  appliedAt: 1001,
                  document: "Example conversation instructions",
                  sources: [
                    {
                      role: "product",
                      text: "Publish intentional conversation messages through the supplied tool.",
                    },
                    {
                      role: "owner",
                      text: "Confirm the desired outcome before changing the plan.",
                    },
                  ],
                }}
              />
            ),
          },
        }}
        thinking={chatThinking({
          computer: agent.computer,
          records,
          header: startup
            ? startupRegion.header
            : {
                agentId: agent.id,
                state: "ready",
                foreground: activity,
              },
          read: mode === "readerError" ? "error" : "ready",
          stale,
          authorized: mode !== "signedOut",
          stop: workStop,
        })}
        messages={{
          region: {
            agentId: agent.id,
            conversationId: "conversation",
            messages,
            through: messages.at(-1)?.order ?? 0n,
            older: older ? BigInt(pageStart) : void 0,
            window: { type: "latest" },
            renderedAt: initial.renderedAt,
          },
          read: mode === "readerError" ? "error" : "ready",
          olderRead: "ready",
          readingOlder: false,
          paginationReset: agent,
          onRead: () => {},
          onOlder: readOlderMessages,
          onLatest: () => floating.followLatest(true),
        }}
        recentRecords={{ ...startupRegion, records }}
        recentRead={recentError ? "error" : "ready"}
        onReadRecent={() => setRecentError(false)}
        product={controlled.product}
        focus={controlled.focus}
        agent={agent}
        copy={copy}
        modelSelection={reviewComputerPlacement ? selection : void 0}
        navigation={null}
        accountControls={null}
        secondaryOverlay={false}
        agentNavigation={
          <AgentNavigation
            basePath=""
            copy={c}
            titleHref="/teams/my/agents"
            createHref="/teams/my/new-agent"
            createLabel={product.profileCopy.newAgent}
            allAgentsLabel="All Agents"
            selectedHandle="corgi"
            agentHref={(handle) => `/teams/my/agents/${handle}/chat`}
            status="ready"
            items={[
              agent,
              {
                ...agent,
                id: "second",
                handle: "bichon",
                name: locale.startsWith("ko") ? "비숑" : "Bichon",
                profileImage: { id: "bichon", assetKey: "02-bichon" },
                paletteKey: "lilac",
              },
            ]}
          />
        }
        conversation={{
          region: startup
            ? startupRegion
            : {
                header: {
                  agentId: agent.id,
                  conversationId: "conversation",
                  state: "ready",
                  source: {
                    agentId: agent.id,
                    conversationId: "conversation",
                    snapshotId: "snapshot",
                  },
                  native: { snapshotId: "snapshot", nativeSessionId: "native" },
                  foreground: activity,
                  workId: activity === "working" ? "work" : void 0,
                },
                records,
                inputs:
                  mode === "queuePages"
                    ? Array.from({ length: 30 - queueStart }, (_, offset) => ({
                        id: `queue-page-${queueStart + offset}`,
                        requestId: `queue-page-${queueStart + offset}`,
                        conversationId: "conversation",
                        acceptedAt: BigInt(queueStart + offset),
                        text: `Queued item ${queueStart + offset}`,
                        observation: "failed" as const,
                      }))
                    : (mode === "queueError" || mode === "queueWaiting") &&
                        !failedDeleted
                      ? [
                          {
                            id:
                              retrySubmitted || mode === "queueWaiting"
                                ? "queue-requeued"
                                : "queue-failed",
                            requestId:
                              retrySubmitted || mode === "queueWaiting"
                                ? "requeued"
                                : "failed",
                            conversationId: "conversation",
                            acceptedAt: 1n,
                            text: "두 저장소의 작업 현황을 정리해줘.",
                            observation:
                              retrySubmitted || mode === "queueWaiting"
                                ? "accepted"
                                : "failed",
                          },
                        ]
                      : mode === "pendingInput" && !nativeRecorded
                        ? [
                            {
                              id: "visual-pending-input",
                              requestId: "visual-pending",
                              conversationId: "conversation",
                              acceptedAt: 1n,
                              text: "두 저장소의 작업 현황을 정리해줘.",
                              observation: "accepted",
                            },
                          ]
                        : [],
                older: older
                  ? { ordinal: BigInt(pageStart), index: 0n }
                  : void 0,
                inputOlder:
                  mode === "queuePages" && queueStart > 0
                    ? {
                        acceptedAt: BigInt(queueStart),
                        requestId: `queue-page-${queueStart}`,
                      }
                    : void 0,
                latestPlan:
                  mode === "textPlan"
                    ? {
                        key: "plan:text-plan",
                        nativeId: "text-plan",
                        kind: "plan",
                        anchor: { ordinal: 4n, index: 0n },
                        updatedOrdinal: 4n,
                        content: [],
                        locations: [],
                        plan: {
                          type: "text",
                          text: "**First**, inspect the current implementation.",
                        },
                      }
                    : null,
                renderedAt: initial.renderedAt,
              },
          read: mode === "readerError" ? "error" : "ready",
          readingOlder: false,
          stop: workStop,
          inputDeletable: true,
          onRetryInput: () => setRetrySubmitted(true),
          onDeleteInput: () => setFailedDeleted(true),
          drafts: {},
          onRead: () => {},
          onOlder: () => {
            floating.preserveHistory();
            if (mode === "queuePages") {
              setQueueStart(0);
              return;
            }
            const start = Math.max(1, pageStart - 10);
            setRecords((current) => [
              ...Array.from({ length: pageStart - start }, (_, index) =>
                fixtureMessage(
                  "assistant",
                  `page-${index + start}`,
                  `Message ${index + start}`,
                  BigInt(index + start),
                ),
              ),
              ...current,
            ]);
            setPageStart(start);
            setOlder(start > 1);
          },
          onLatest: () => floating.followLatest(true),
          onHistory: (record) => {
            setOpened(false);
            setHistoryFocus(record?.key ?? null);
            setHistoryOpened(true);
          },
          onQuestionOption: () => {},
          onQuestionField: () => {},
          onAnswer: () => {},
        }}
        input={input}
        files={{
          selected: selectedFiles,
          selecting: writable && attachmentPicker !== "disabled",
          error: attachmentUnavailable ? "unavailable" : null,
          openPicker: () => {
            const available = attachmentPicker === "enabled";
            setAttachmentUnavailable(!available);
            return available;
          },
          add: (files) => setSelectedFiles((current) => [...current, ...files]),
          remove: (index) =>
            setSelectedFiles((current) =>
              current.filter((_, position) => position !== index),
            ),
        }}
        enqueuePending={false}
        inputError={mode === "inputError" ? copy.connectionError : void 0}
        activity={mode === "readerError" ? "unavailable" : displayedActivity}
        writable={writable}
        nativeWritable={nativeWritable}
        stoppable={
          nativeWritable || mode === "sending" || mode === "readerError"
        }
        sendable={writable && Boolean(input.trim())}
        status={presentation.label}
        statusLoading={presentation.refreshing}
        statusWorking={presentation.working}
        activityError={
          presentation.issue
            ? {
                title: presentation.label,
                description:
                  presentation.issue === "authenticationRequired"
                    ? copy.authenticationRequiredDetail
                    : copy.codexExecutableMissingDetail,
              }
            : void 0
        }
        opened={opened}
        historyOpened={historyOpened}
        historyContent={
          historyOpened ? (
            <StaticHistory
              records={records}
              copy={copy}
              name={name}
              focus={historyFocus}
            />
          ) : null
        }
        onCloseHistory={() => {
          setHistoryOpened(false);
          setOpened(true);
        }}
        {...chatNavigation}
        onOpen={() => setOpened(true)}
        onClose={() => {
          setSettingsPage(null);
          setOpened(false);
        }}
        onInput={setInput}
        onSend={() => {
          if (mode === "inputError") {
            return;
          }
          if (!writable || !input.trim()) {
            return;
          }
          floating.followLatest();
          setRecords((previous) => [
            ...previous,
            fixtureMessage(
              "user",
              `user-${previous.length}`,
              input,
              BigInt(previous.length + 1),
            ),
          ]);
          setInput("");
          setActivity("idle");
        }}
        onStop={() => setWorkStop("published")}
        floating={floating}
      />
      {mode === "indicatorMotion" ? (
        <div style={{ position: "fixed", right: 0, bottom: 0, zIndex: 1000 }}>
          <button
            type="button"
            onClick={() => setComputerProgress(!computerProgress)}
          >
            Change fixture progress
          </button>
          <button
            type="button"
            onClick={() => setWaitingForInput(!waitingForInput)}
          >
            Toggle fixture input wait
          </button>
          <button
            type="button"
            onClick={() =>
              setActivity(activity === "idle" ? "working" : "idle")
            }
          >
            Toggle fixture activity
          </button>
        </div>
      ) : null}
      {mode === "pendingInput" ? (
        <button
          type="button"
          style={{ position: "fixed", top: 0, right: 0, zIndex: 1000 }}
          onClick={() => {
            setRecords((previous) => [
              ...previous,
              fixtureMessage(
                "user",
                "visual-recorded",
                "두 저장소의 작업 현황을 정리해줘.",
                3n,
              ),
            ]);
            setNativeRecorded(true);
          }}
        >
          Record pending input
        </button>
      ) : null}
      {mode === "unread" || mode === "pagination" ? (
        <div style={{ position: "fixed", top: 0, right: 0, zIndex: 1000 }}>
          <button
            type="button"
            onClick={() =>
              setRecords((previous) => [
                ...previous,
                fixtureMessage(
                  "assistant",
                  `remote-${previous.length}`,
                  `Unread message ${previous.length}`,
                  (previous.at(-1)?.anchor.ordinal ?? 0n) + 1n,
                ),
              ])
            }
          >
            Receive message
          </button>
          <button
            type="button"
            onClick={() => {
              const question: ConversationRecord = {
                ...fixtureMessage(
                  "assistant",
                  `question-${records.length}`,
                  "",
                  BigInt(records.length + 1),
                ),
                kind: "request",
                question: { type: "form", title: "New question", fields: [] },
                responder: { token: "fixture-only" },
              };
              setRecords((previous) => [...previous, question]);
            }}
          >
            Receive question
          </button>
          <button
            type="button"
            onClick={() =>
              setRecords((previous) =>
                previous.map((record) =>
                  record.nativeId === "assistant-one"
                    ? {
                        ...record,
                        updatedOrdinal: record.updatedOrdinal + 100n,
                        content: [
                          ...record.content,
                          { type: "text", text: "\nUpdated earlier reply." },
                        ],
                      }
                    : record,
                ),
              )
            }
          >
            Update earlier reply
          </button>
        </div>
      ) : null}
    </>
  );
}
const meta = {
  title: "Chat/Conversation",
  component: Fixture,
  parameters: { layout: "fullscreen" },
  args: { mode: "connected", locale: "ko-KR", name: "코기" },
} satisfies Meta<typeof Fixture>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Connected: Story = {};
export const AttachmentPicker: Story = {
  args: { attachmentPicker: "enabled" },
  globals: { locale: "ko-KR" },
};
export const AttachmentPickerDisabled: Story = {
  args: { attachmentPicker: "disabled" },
  globals: { locale: "ko-KR" },
};
export const AttachmentPickerUnavailable: Story = {
  args: { attachmentPicker: "unavailable" },
  globals: { locale: "ko-KR", colorScheme: "dark" },
};
export const DensityStudy: Story = {
  args: {
    mode: "connected",
    name: "찹츄",
    densityStudy: true,
    reviewComputerPlacement: true,
  },
  globals: { locale: "ko-KR", colorScheme: "light" },
};
export const RecentRecordError: Story = {
  args: {
    mode: "review",
    initialActivityOpened: true,
    initialRecentError: true,
  },
};
export const ComposerRequestError: Story = { args: { mode: "inputError" } };
export const QueueDeliveryError: Story = { args: { mode: "queueError" } };
export const QueueWaiting: Story = { args: { mode: "queueWaiting" } };
export const QueuePages: Story = { args: { mode: "queuePages" } };
export const UnreadMessages: Story = {
  args: { mode: "unread", locale: "en-US", name: "Corgi" },
};
export const ReviewAllRecords: Story = { args: { mode: "review" } };
export const RecordPresentation: Story = { args: { mode: "presentation" } };
export const UnderfilledPagination: Story = {
  args: {
    mode: "pagination",
    underfilled: true,
    locale: "en-US",
    name: "Corgi",
  },
};
export const AutomaticPagination: Story = {
  args: { mode: "pagination", locale: "en-US", name: "Corgi" },
};
export const ActivitySheet: Story = {
  args: { mode: "review", initialActivityOpened: true },
};
export const ActivityComputerRunning: Story = {
  args: {
    mode: "review",
    name: "찹츄",
    initialActivityOpened: true,
    reviewComputerPlacement: true,
  },
  globals: { locale: "ko-KR", colorScheme: "dark" },
};
export const ActivityComputerStopped: Story = {
  ...ActivityComputerRunning,
  args: { ...ActivityComputerRunning.args, mode: "stopped" },
};
export const ActivitySupply07Navigation: Story = {
  ...ActivityComputerRunning,
  name: "Settings 07 · In-sheet navigation (dark)",
};
export const ActivitySupply08NavigationLight: Story = {
  ...ActivitySupply07Navigation,
  name: "Settings 08 · In-sheet navigation (light)",
  globals: { locale: "ko-KR", colorScheme: "light" },
};
export const ActivityTasks: Story = {
  args: {
    ...ActivitySupply08NavigationLight.args,
    locale: "ko-KR",
    name: "두부",
    tasks: "preview",
  },
  globals: ActivitySupply08NavigationLight.globals,
};
export const ActivityTaskList: Story = {
  ...ActivityTasks,
  args: { ...ActivityTasks.args, tasks: "list" },
};
export const ActivityTaskDetail: Story = {
  ...ActivityTasks,
  args: { ...ActivityTasks.args, tasks: "detail" },
};
export const ActivityTasksEmpty: Story = {
  ...ActivityTasks,
  args: { ...ActivityTasks.args, tasks: "empty" },
};
export const ActivityModelReadFailed: Story = {
  ...ActivitySupply08NavigationLight,
  name: "Activity model read failed",
  args: {
    ...ActivitySupply08NavigationLight.args,
    initialModelReadFailed: true,
  },
};
export const Idle: Story = { args: { mode: "idle" } };
export const VoiceMissingMicrophone: Story = {
  args: {
    mode: "idle",
    name: "찹츄",
    reviewComputerPlacement: true,
    voice: { phase: "idle", error: "microphoneMissing" },
  },
};
export const VoicePermission: Story = {
  args: { mode: "idle", voice: { phase: "idle", error: "microphone" } },
};
export const VoiceInterrupted: Story = {
  args: { mode: "idle", voice: { phase: "idle", error: "interrupted" } },
};
export const VoiceConnecting: Story = {
  args: { mode: "idle", voice: { phase: "connecting" } },
};
export const VoiceConversation: Story = {
  args: { mode: "idle", voice: { phase: "listening", elapsed: "02:18" } },
};
export const VoiceMuted: Story = {
  args: { mode: "idle", voice: { phase: "muted", elapsed: "02:18" } },
};

export const NoPlanActivity: Story = { args: { mode: "empty" } };
export const ComposerEmpty: Story = {
  args: { mode: "empty", locale: "en-US", name: "Corgi" },
};
export const Stopped: Story = { args: { mode: "stopped" } };
export const StartTransition: Story = {
  args: { mode: "stopped", simulateStart: true },
};
export const FailedStart: Story = { args: { mode: "startError" } };
export const Disconnected: Story = { args: { mode: "disconnected" } };
export const Unknown: Story = { args: { mode: "unknown" } };
export const Stale: Story = { args: { mode: "stale" } };
export const StaleStopped: Story = { args: { mode: "staleStopped" } };
export const SignedOut: Story = { args: { mode: "signedOut" } };
export const Empty: Story = { args: { mode: "empty" } };
export const PendingInput: Story = { args: { mode: "pendingInput" } };
export const InputRecorded: Story = { args: { mode: "inputRecorded" } };
export const ComputerStarting: Story = { args: { mode: "computerStarting" } };
export const ComputerStopping: Story = { args: { mode: "computerStopping" } };
export const ComputerRestarting: Story = {
  args: { mode: "computerRestarting" },
};
export const StatusRefreshing: Story = { args: { mode: "statusRefreshing" } };
export const IndicatorMotion: Story = { args: { mode: "indicatorMotion" } };
export const NativeFailed: Story = { args: { mode: "nativeFailed" } };
export const AuthenticationRequired: Story = {
  args: { mode: "authenticationRequired" },
};
export const NativeStarting: Story = { args: { mode: "nativeStarting" } };
export const NotStarted: Story = { args: { mode: "notStarted" } };
export const SendingWithActiveWork: Story = {
  args: { mode: "sending", locale: "en-US", name: "Corgi" },
};
export const ReaderErrorWithActiveWork: Story = {
  args: { mode: "readerError", locale: "en-US", name: "Corgi" },
};
export const TextPlan: Story = {
  args: { mode: "textPlan", locale: "en-US", name: "Corgi" },
};
export const English: Story = { args: { locale: "en-US", name: "Corgi" } };
export const Japanese: Story = { args: { locale: "ja-JP", name: "コーギー" } };
export const French: Story = {
  args: { locale: "fr-FR", name: "Compagnon de recherche au nom très long" },
};
