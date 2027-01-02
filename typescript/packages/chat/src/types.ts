import type { ChatAttempt } from "./containers/useChatSubmissions";
import type { AttachmentAccess } from "./components/ChatFiles";
import type { ModelSelectionControls } from "./components/ModelSelection";
import type { FloatingChat } from "./containers/useFloatingChat";
import type { ChatCopy } from "./copy";
import type { AgentPaletteKey } from "@chapchoo/web-core/agent-profile";
import type { ConversationActivity } from "@chapchoo/web-core/conversation-activity";
import type {
  DraftValue,
  QuestionDraft,
} from "@chapchoo/web-core/conversation-form";
import type { ConversationMessageRegion } from "@chapchoo/web-core/conversation-message-types";
import type {
  ConversationAnswer,
  ConversationRecord,
  ConversationRegion,
  RetainedInputView,
} from "@chapchoo/web-core/conversation-types";
import type { MouseEventHandler, ReactNode, RefObject } from "react";

export type ChatSettingsPage = "supply" | "prompt";
export type ChatFileError =
  | "unavailable"
  | "upload"
  | "fileBytes"
  | "messageBytes"
  | "count"
  | "reselect";
export type ChatSettingsPages = Record<
  ChatSettingsPage,
  { title: string; content: ReactNode }
> & {
  backLabel: string;
  page: ChatSettingsPage | null;
  onPageChange: (page: ChatSettingsPage | null) => void;
};
export interface MessageControls {
  region: ConversationMessageRegion;
  read: "ready" | "loading" | "error";
  olderRead: "ready" | "loading" | "error";
  readingOlder: boolean;
  paginationReset: object;
  onRead: () => void;
  onOlder: () => void;
  onLatest: () => void;
}
export interface ChatSubmission {
  agentId: string;
  conversationId?: string;
  /** Its first upload already resolved the Chat ID before the first header read. */
  awaitingFirstHeader?: boolean;
  requestId: string;
  text: string;
  fileNames: string[];
  bubbleId: string;
  failure?: boolean;
  removing?: boolean;
  retry: ChatAttempt;
}
export interface ConversationControls {
  submissions?: readonly ChatSubmission[];
  onRetrySubmission?: (attempt: ChatAttempt) => void;
  onRemoveSubmission?: (attempt: ChatAttempt) => void;
  region: ConversationRegion;
  read: "ready" | "loading" | "error";
  readingOlder: boolean;
  olderRead?: "ready" | "loading" | "error";
  paginationReset?: object;
  stop: "idle" | "submitting" | "pending" | "published" | "rejected";
  stopError?: RequestError;
  drafts: Partial<Record<string, QuestionDraft>>;
  answerErrors?: Partial<Record<string, AnswerRequestError>>;
  onRead: () => void;
  inputActions?: Partial<Record<string, RetainedInputAction>>;
  inputDeletable?: boolean;
  inputRetryDisabled?: boolean;
  onRetryInput?: (input: RetainedInputView) => void;
  onDeleteInput?: (input: RetainedInputView) => void;
  onOlder: () => void;
  onLatest: () => void;
  onHistory: (record?: ConversationRecord) => void;
  onQuestionOption: (record: ConversationRecord, optionId: string) => void;
  onQuestionField: (
    record: ConversationRecord,
    name: string,
    value: DraftValue | null,
  ) => void;
  onAnswer: (record: ConversationRecord, answer?: ConversationAnswer) => void;
}
export interface RetainedInputAction {
  operation: "delete" | "retry";
  error?: RequestError;
}
export interface AnswerRequestError {
  requestId: string;
  error: RequestError;
  correctable: boolean;
}
export interface ChatAgent {
  id: string;
  name: string;
  paletteKey: AgentPaletteKey;
  profileImage: { assetKey: string };
}
export interface ChatFocus {
  statusRef: RefObject<HTMLButtonElement | null>;
  navigationRef: RefObject<HTMLButtonElement | null>;
  desktopNavigationRef: RefObject<HTMLButtonElement | null>;
  activityClosed: () => void;
  navigationClosed: () => void;
  nestedClosed: () => void;
}
export type RequestError = "connection" | "server" | "rejected";
export type VoiceFailure =
  | "busy"
  | "microphone"
  | "microphoneMissing"
  | "microphoneUnavailable"
  | "authentication"
  | "connection"
  | "interrupted"
  | "unsupported";
export interface ChatProps {
  voice?: {
    phase: "idle" | "connecting" | "listening" | "muted" | "resuming";
    elapsed?: string;
    error?: VoiceFailure;
    microphonePermissionHelp?: string;
    dismissError: () => void;
    canStart?: boolean;
    start: () => void;
    toggleMute: () => void;
    end: () => void;
    waitForEnd?: () => Promise<boolean>;
  };
  agent: ChatAgent;
  locale: string;
  basePath: string;
  detailLink: { href: string; onClick?: MouseEventHandler<HTMLAnchorElement> };
  attachmentAccess?: AttachmentAccess;
  windowControls?: ReactNode;
  headerControls?: ReactNode;
  statusAction?: ReactNode;
  statusFeedback?: ReactNode;
  navigationOverlay?: ReactNode;
  taskSheet?: import("./AgentTasks").TaskSheet;
  workApprovalNotification?: { id: string; handled: () => void };
  activityNotice?: ReactNode;
  activityControls?: ReactNode;
  nestedActivityOpen?: boolean;
  activityOverlay?: ReactNode;
  copy: ChatCopy;
  settingsPages: ChatSettingsPages;
  modelSelection?: ModelSelectionControls;
  conversation: ConversationControls;
  messages: MessageControls;
  notifications?: import("./containers/useChatNotifications").ChatNotificationControls;
  recentRecords: ConversationRegion;
  recentRead: "ready" | "loading" | "error";
  onReadRecent: () => void;
  input: string;
  files: {
    selected: File[];
    selecting: boolean;
    uploadProgress?: { completed: number; total: number };
    error: ChatFileError | null;
    failedNames?: string[];
    openPicker: () => boolean;
    add: (files: File[]) => void;
    remove: (index: number) => void;
  };
  inputError?: string;
  activity: ConversationActivity;
  thinking: boolean;
  writable: boolean;
  nativeWritable: boolean;
  stoppable: boolean;
  stopDisabled?: boolean;
  sendable: boolean;
  status: string;
  statusLoading?: boolean;
  statusWorking?: true;
  activityError?: { title: string; description: string };
  opened: boolean;
  historyOpened: boolean;
  historyContent: ReactNode;
  onCloseHistory: () => void;
  onOpen: () => void;
  onClose: () => void;
  onInput: (value: string) => void;
  onSend: () => void;
  onStop: () => void;
  floating: FloatingChat;
  focus: ChatFocus;
}
