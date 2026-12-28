import { recordCopy } from "./recordCopy.ts";
import type { RecordCopy } from "./recordCopy";
import type { RequestError, VoiceFailure } from "./types";
import type { ConversationActivity } from "@chapchoo/web-core/conversation-activity";
import type {
  InputPreparation,
  RetainedInputView,
} from "@chapchoo/web-core/conversation-types";

export interface ChatCopy {
  records: RecordCopy;
  workSummary: {
    label: string;
    waiting: string;
    pending: string;
    inProgress: string;
    completed: string;
  };
  activity: string;
  systemPrompt: string;
  settings: string;
  close: string;
  message: string;
  signInRequired: string;
  identityReadError: string;
  connectionError: string;
  serverRequestError: string;
  requestRejected: string;
  you: string;
  send: string;
  voice: Record<
    | "start"
    | "end"
    | "mute"
    | "resume"
    | "connecting"
    | "listening"
    | "muted"
    | "resuming"
    | "retry"
    | "macMicrophoneHelp",
    string
  > & { errors: Record<VoiceFailure, { title: string; help: string }> };
  latest: string;
  scrollDown: string;
  newMessages: string;
  collapseSidebar: string;
  expandSidebar: string;
  menu: string;
  detail: string;
  idle: string;
  working: string;
  thinking: string;
  usingComputer: string;
  composing: string;
  usingExternalTool: string;
  usingIntegration: (name: string) => string;
  requiresAction: string;
  unavailable: string;
  notStarted: string;
  authenticationRequired: string;
  authenticationRequiredDetail: string;
  computerStartRequestError: string;
  codexExecutableMissingDetail: string;
  codexSpawnFailedDetail: string;
  starting: string;
  startFailed: string;
  sourceUnavailable: string;
  retirementUnknown: string;
  sourceUnavailableDetail: string;
  authenticationSettings: string;
  stop: string;
  empty: string;
  input: string;
  codex: string;
  loading: string;
  error: string;
  recordsError: string;
  activityRefreshError: string;
  deliveryUnconfirmed: string;
  setAside: string;
  retry: string;
  deliveryFailed: string;
  deliveryWarning: string;
  retryMessage: string;
  deleteMessage: string;
  deletingMessage: string;
  older: string;
  history: string;
  plan: string;
  execution: string;
  tools: string;
  toolInput: string;
  toolOutput: string;
  thought: string;
  terminal: string;
  notice: string;
  permission: string;
  question: string;
  answer: string;
  characters: string;
  items: string;
  pattern: string;
  format: string;
  cancel: string;
  decline: string;
  yes: string;
  no: string;
  optional: string;
  required: string;
  include: string;
  omitted: string;
  emptyValue: string;
  selected: string;
  invalid: string;
  unsupported: string;
  accepted: string;
  preparing: string;
  inserted: string;
  steered: string;
  failed: string;
  sending: string;
  delivered: string;
  rejected: string;
  selectPermission: string;
  submitting: string;
  stopRejected: string;
  pending: string;
  published: string;
  nativeStatuses: Partial<Record<string, string>>;
  permissionScopes: Partial<Record<string, string>>;
}
const en: ChatCopy = {
  records: recordCopy("en"),
  workSummary: {
    label: "Current work",
    waiting: "Waiting for your reply",
    pending: "Pending",
    inProgress: "In progress",
    completed: "Completed",
  },
  activity: "Activity",
  systemPrompt: "System prompt",
  settings: "Settings",
  close: "Close",
  message: "Message",
  connectionError: "A connection error interrupted the request.",
  signInRequired: "Sign in to open this conversation.",
  identityReadError: "Could not load your sign-in information.",
  serverRequestError:
    "The server encountered an error while processing the request.",
  requestRejected: "The server rejected the request.",
  send: "Send",
  voice: {
    start: "Start voice conversation",
    end: "End voice conversation",
    mute: "Mute microphone",
    resume: "Turn microphone on",
    connecting: "Connecting…",
    listening: "Voice conversation",
    muted: "Microphone off",
    resuming: "Turning microphone on…",
    retry: "Try again",
    macMicrophoneHelp: "Allow microphone access in System Settings.",
    errors: {
      busy: {
        title: "Another device is in this call",
        help: "End the call there, then try again.",
      },
      microphone: {
        title: "Microphone access is blocked",
        help: "Allow microphone access in your browser and system settings.",
      },
      microphoneMissing: {
        title: "No microphone found",
        help: "Connect a microphone or headset.",
      },
      microphoneUnavailable: {
        title: "Couldn’t start the microphone",
        help: "Check your audio input settings.",
      },
      authentication: {
        title: "Sign-in required",
        help: "Sign in again to start a call.",
      },
      unsupported: {
        title: "This connection doesn’t support calls",
        help: "You can still send a message.",
      },
      connection: {
        title: "The call could not connect",
        help: "Check your network connection and try again.",
      },
      interrupted: {
        title: "The call was disconnected",
        help: "Check your network connection.",
      },
    },
  },
  you: "You",
  latest: "Jump to latest",
  scrollDown: "Scroll down",
  newMessages: "View new messages",
  collapseSidebar: "Collapse sidebar",
  expandSidebar: "Expand sidebar",
  menu: "Agents and conversations",
  detail: "Agent details",
  idle: "Ready to chat",
  working: "Working",
  thinking: "Thinking",
  usingComputer: "Using computer",
  composing: "Writing",
  usingExternalTool: "Using external tool",
  usingIntegration: (name) => `Using ${name}`,
  requiresAction: "Waiting for your answer",
  unavailable: "Check {harness} connection",
  notStarted: "Send a message to start",
  authenticationRequired: "Codex authentication required",
  authenticationRequiredDetail:
    "No Codex authentication is selected for this agent.",
  computerStartRequestError: "Computer start request error",
  codexExecutableMissingDetail:
    "The Codex executable was not found at the path configured on the computer.",
  codexSpawnFailedDetail: "The computer could not start the Codex process.",
  starting: "{harness} running",
  startFailed: "{harness} failed to start",
  sourceUnavailable: "{harness} conversation could not be opened",
  retirementUnknown: "Could not prepare the {harness} conversation",
  sourceUnavailableDetail:
    "Codex could not prepare the data needed to continue this conversation.",
  authenticationSettings: "Codex authentication settings",
  stop: "Stop work",
  empty: "What shall we work on today?",
  input: "Send a message",
  codex: "Codex",
  loading: "Loading conversation…",
  error: "Conversation could not be updated",
  recordsError: "Could not load conversation records.",
  activityRefreshError: "Could not refresh work status.",
  retry: "Read again",
  deliveryUnconfirmed:
    "Delivery is unconfirmed. You can write a new message while the original stays in Chat.",
  setAside: "Set aside",
  deliveryFailed: "Delivery failed",
  deliveryWarning:
    "This message may have been delivered. Check the conversation history.",
  retryMessage: "Send again",
  deleteMessage: "Remove",
  deletingMessage: "Deleting…",
  older: "Load older records",
  history: "Full history",
  plan: "Current plan",
  execution: "Agent work",
  tools: "Tool activity",
  toolInput: "Tool input",
  toolOutput: "Tool output",
  thought: "Reasoning",
  terminal: "Terminal",
  notice: "Notice",
  permission: "Permission",
  question: "Question",
  answer: "Send answers",
  characters: "Characters",
  items: "Items",
  pattern: "Pattern",
  format: "Format",
  cancel: "Cancel",
  decline: "Decline",
  yes: "Yes",
  no: "No",
  optional: "Optional",
  required: "Required",
  include: "Provide an answer",
  omitted: "Not answered",
  emptyValue: "Empty answer",
  selected: "Selected",
  invalid: "Check this answer",
  unsupported: "This request cannot be answered",
  accepted: "Accepted",
  preparing: "Preparing",
  inserted: "Delivered to the agent",
  steered: "Steering delivered",
  failed: "Delivery failed",
  sending: "Sending…",
  delivered: "Response delivered",
  rejected: "Response rejected",
  selectPermission: "Choose a permission option.",
  submitting: "Sending stop request…",
  stopRejected: "The stop request was rejected.",
  pending: "Stop requested",
  published: "Cancellation sent",
  nativeStatuses: {
    pending: "Not started",
    in_progress: "Working",
    completed: "Completed",
    failed: "Failed",
    cancelled: "Cancelled",
  },
  permissionScopes: {
    allow_once: "Allow once",
    allow_always: "Always allow",
    reject_once: "Reject once",
    reject_always: "Always reject",
  },
};
const ko: ChatCopy = {
  records: recordCopy("ko"),
  workSummary: {
    label: "현재 작업",
    waiting: "답변 대기 중",
    pending: "시작 전",
    inProgress: "진행 중",
    completed: "완료",
  },
  activity: "작업 상태",
  systemPrompt: "시스템 프롬프트",
  settings: "설정",
  close: "닫기",
  message: "메시지",
  connectionError: "요청을 보내는 중 연결 오류가 발생했습니다.",
  signInRequired: "대화를 열려면 로그인해 주세요.",
  identityReadError: "로그인 정보를 불러오지 못했습니다.",
  serverRequestError: "서버에서 요청을 처리하는 중 오류가 발생했습니다.",
  requestRejected: "서버가 요청을 거절했습니다.",
  you: "나",
  send: "보내기",
  voice: {
    start: "음성 대화 시작",
    end: "음성 대화 종료",
    mute: "마이크 끄기",
    resume: "마이크 켜기",
    connecting: "연결 중…",
    listening: "음성 대화",
    muted: "음소거됨",
    resuming: "마이크 켜는 중…",
    retry: "다시 시도",
    macMicrophoneHelp: "시스템 설정에서 마이크 사용을 허용해 주세요.",
    errors: {
      busy: {
        title: "다른 기기에서 통화 중이에요",
        help: "해당 기기에서 통화를 종료한 뒤 다시 시도해 주세요.",
      },
      microphone: {
        title: "마이크 사용이 차단됐어요",
        help: "브라우저와 시스템 설정에서 마이크 사용을 허용해 주세요.",
      },
      microphoneMissing: {
        title: "마이크를 찾을 수 없어요",
        help: "마이크나 헤드셋을 연결해 주세요.",
      },
      microphoneUnavailable: {
        title: "마이크를 켤 수 없어요",
        help: "오디오 입력 설정을 확인해 주세요.",
      },
      authentication: {
        title: "로그인이 필요해요",
        help: "다시 로그인한 뒤 통화를 시작해 주세요.",
      },
      unsupported: {
        title: "현재 연결에서는 통화를 지원하지 않아요",
        help: "메시지는 보낼 수 있어요.",
      },
      connection: {
        title: "통화에 연결하지 못했어요",
        help: "네트워크 연결을 확인한 뒤 다시 시도해 주세요.",
      },
      interrupted: {
        title: "통화 연결이 끊겼어요",
        help: "네트워크 연결을 확인해 주세요.",
      },
    },
  },
  latest: "최신 대화로 이동",
  scrollDown: "아래로 이동",
  newMessages: "새 메시지 보기",
  collapseSidebar: "사이드바 접기",
  expandSidebar: "사이드바 펼치기",
  menu: "에이전트와 대화",
  detail: "에이전트 상세",
  idle: "대화 가능",
  working: "작업 중",
  thinking: "생각 중",
  usingComputer: "컴퓨터 사용 중",
  composing: "작성 중",
  usingExternalTool: "외부 도구 사용 중",
  usingIntegration: (name) => `${name} 사용 중`,
  requiresAction: "답변을 기다리는 중",
  unavailable: "{harness} 연결 확인 필요",
  notStarted: "메시지를 보내 대화 시작",
  authenticationRequired: "Codex 인증 필요",
  authenticationRequiredDetail: "이 에이전트에 선택된 Codex 인증이 없습니다.",
  computerStartRequestError: "컴퓨터 시작 요청 오류",
  codexExecutableMissingDetail:
    "컴퓨터에 설정된 경로에서 Codex 실행 파일을 찾지 못했습니다.",
  codexSpawnFailedDetail: "컴퓨터에서 Codex 프로세스를 시작하지 못했습니다.",
  starting: "{harness} 실행 중",
  startFailed: "{harness} 실행 실패",
  sourceUnavailable: "{harness} 대화를 열지 못했습니다",
  retirementUnknown: "{harness} 대화를 준비하지 못했습니다",
  sourceUnavailableDetail:
    "Codex가 이 대화를 이어가는 데 필요한 데이터를 준비하지 못했습니다.",
  authenticationSettings: "Codex 인증 설정",
  stop: "작업 중지",
  empty: "오늘은 어떤 일을 함께 해볼까요?",
  input: "메시지 보내기",
  codex: "Codex",
  loading: "대화 불러오는 중…",
  error: "대화를 갱신하지 못했습니다",
  recordsError: "대화 기록을 불러오지 못했습니다.",
  activityRefreshError: "작업 상태를 갱신하지 못했습니다.",
  retry: "다시 불러오기",
  deliveryUnconfirmed:
    "전달 여부를 확인하지 못했습니다. 기존 메시지를 채팅에 남겨 두고 새 메시지를 작성할 수 있습니다.",
  setAside: "보류하기",
  deliveryFailed: "전송 실패",
  deliveryWarning: "이미 전달됐을 수 있어요. 대화 기록을 확인해 주세요.",
  retryMessage: "다시 보내기",
  deleteMessage: "제거",
  deletingMessage: "삭제 중…",
  older: "이전 기록 불러오기",
  history: "전체 기록",
  plan: "현재 계획",
  execution: "에이전트 작업",
  tools: "도구 작업",
  toolInput: "도구 입력",
  toolOutput: "도구 출력",
  thought: "추론",
  terminal: "터미널",
  notice: "알림",
  permission: "권한 요청",
  question: "질문",
  answer: "답변 보내기",
  characters: "글자 수",
  items: "항목 수",
  pattern: "입력 패턴",
  format: "형식",
  cancel: "취소",
  decline: "거절",
  yes: "예",
  no: "아니요",
  optional: "선택 항목",
  required: "필수 항목",
  include: "답변 입력",
  omitted: "답변하지 않음",
  emptyValue: "빈 답변",
  selected: "선택됨",
  invalid: "답변을 확인해 주세요",
  unsupported: "이 요청에는 답변할 수 없습니다",
  accepted: "접수됨",
  preparing: "준비 중",
  inserted: "에이전트에 전달됨",
  steered: "실행 중 지시로 전달됨",
  failed: "전달 실패",
  sending: "보내는 중…",
  delivered: "응답 전달됨",
  rejected: "응답이 거부됨",
  pending: "중지 요청됨",
  selectPermission: "권한 옵션을 선택해 주세요.",
  submitting: "중지 요청을 보내는 중…",
  stopRejected: "중지 요청이 거절되었습니다.",
  published: "취소 요청 전달됨",
  nativeStatuses: {
    pending: "시작 전",
    in_progress: "진행 중",
    completed: "완료",
    failed: "실패",
    cancelled: "취소됨",
  },
  permissionScopes: {
    allow_once: "한 번 허용",
    allow_always: "항상 허용",
    reject_once: "한 번 거절",
    reject_always: "항상 거절",
  },
};
const ja: ChatCopy = {
  records: recordCopy("ja"),
  workSummary: {
    label: "現在の作業",
    waiting: "返信待ち",
    pending: "未着手",
    inProgress: "進行中",
    completed: "完了",
  },
  activity: "作業状況",
  systemPrompt: "システムプロンプト",
  settings: "設定",
  close: "閉じる",
  message: "メッセージ",
  connectionError: "リクエストの送信中に接続エラーが発生しました。",
  signInRequired: "会話を開くにはログインしてください。",
  identityReadError: "ログイン情報を読み込めませんでした。",
  serverRequestError: "サーバーでリクエストの処理中にエラーが発生しました。",
  requestRejected: "サーバーがリクエストを拒否しました。",
  you: "あなた",
  send: "送信",
  voice: {
    start: "音声会話を開始",
    end: "音声会話を終了",
    mute: "マイクをオフ",
    resume: "マイクをオン",
    connecting: "接続中…",
    listening: "音声会話中",
    muted: "マイクはオフです",
    resuming: "マイクをオンにしています…",
    retry: "再試行",
    macMicrophoneHelp: "システム設定でマイクの使用を許可してください。",
    errors: {
      busy: {
        title: "別の端末で通話中です",
        help: "その端末で通話を終了してから、もう一度お試しください。",
      },
      microphone: {
        title: "マイクの使用がブロックされています",
        help: "ブラウザとシステムの設定でマイクの使用を許可してください。",
      },
      microphoneMissing: {
        title: "マイクが見つかりません",
        help: "マイクまたはヘッドセットを接続してください。",
      },
      microphoneUnavailable: {
        title: "マイクを起動できません",
        help: "音声入力の設定を確認してください。",
      },
      authentication: {
        title: "ログインが必要です",
        help: "再度ログインしてから通話を開始してください。",
      },
      unsupported: {
        title: "この接続では通話できません",
        help: "メッセージは送信できます。",
      },
      connection: {
        title: "通話に接続できませんでした",
        help: "ネットワーク接続を確認してから、もう一度お試しください。",
      },
      interrupted: {
        title: "通話が切断されました",
        help: "ネットワーク接続を確認してください。",
      },
    },
  },
  latest: "最新の会話へ",
  scrollDown: "下へ移動",
  newMessages: "新しいメッセージを見る",
  collapseSidebar: "サイドバーを閉じる",
  expandSidebar: "サイドバーを開く",
  menu: "エージェントと会話",
  detail: "エージェントの詳細",
  idle: "会話できます",
  working: "作業中",
  thinking: "考え中",
  usingComputer: "コンピューターを使用中",
  composing: "作成中",
  usingExternalTool: "外部ツールを使用中",
  usingIntegration: (name) => `${name} を使用中`,
  requiresAction: "回答を待っています",
  unavailable: "{harness}の接続を確認してください",
  notStarted: "メッセージを送って会話を開始",
  authenticationRequired: "Codexの認証が必要です",
  authenticationRequiredDetail:
    "このエージェントのCodex認証が選択されていません。",
  computerStartRequestError:
    "コンピューターの起動リクエストでエラーが発生しました",
  codexExecutableMissingDetail:
    "コンピューターで設定されたパスにCodexの実行ファイルが見つかりませんでした。",
  codexSpawnFailedDetail:
    "コンピューターでCodexプロセスを起動できませんでした。",
  starting: "{harness} 実行中",
  startFailed: "{harness}の起動に失敗しました",
  sourceUnavailable: "{harness}の会話を開けませんでした",
  retirementUnknown: "{harness}の会話を準備できませんでした",
  sourceUnavailableDetail:
    "Codexがこの会話の続行に必要なデータを準備できませんでした。",
  authenticationSettings: "Codex認証の設定",
  stop: "作業を停止",
  empty: "今日は何を一緒にしましょうか？",
  input: "メッセージを送る",
  codex: "Codex",
  loading: "会話を読み込み中…",
  error: "会話を更新できませんでした",
  recordsError: "会話の記録を読み込めませんでした。",
  activityRefreshError: "作業状況を更新できませんでした。",
  retry: "再読み込み",
  deliveryUnconfirmed:
    "配信を確認できません。元のメッセージをチャットに残したまま、新しいメッセージを書けます。",
  setAside: "保留する",
  deliveryFailed: "送信失敗",
  deliveryWarning:
    "すでに届いている可能性があります。会話履歴を確認してください。",
  retryMessage: "再送信",
  deleteMessage: "削除",
  deletingMessage: "削除中…",
  older: "以前の記録を読み込む",
  history: "すべての記録",
  plan: "現在の計画",
  execution: "エージェントの作業",
  tools: "ツールの動作",
  toolInput: "ツールの入力",
  toolOutput: "ツールの出力",
  thought: "推論",
  terminal: "ターミナル",
  notice: "通知",
  permission: "権限の確認",
  question: "質問",
  answer: "回答を送信",
  characters: "文字数",
  items: "項目数",
  pattern: "入力パターン",
  format: "形式",
  cancel: "キャンセル",
  decline: "辞退",
  yes: "はい",
  no: "いいえ",
  optional: "任意",
  required: "必須",
  include: "回答する",
  omitted: "未回答",
  emptyValue: "空の回答",
  selected: "選択済み",
  invalid: "回答を確認してください",
  unsupported: "このリクエストには回答できません",
  accepted: "受付済み",
  preparing: "準備中",
  inserted: "エージェントへ配信済み",
  steered: "実行中の指示を配信済み",
  failed: "配信失敗",
  sending: "送信中…",
  delivered: "応答を配信済み",
  rejected: "応答が拒否されました",
  pending: "停止を要求しました",
  selectPermission: "権限の選択肢を選んでください。",
  submitting: "停止リクエストを送信中…",
  stopRejected: "停止リクエストが拒否されました。",
  published: "キャンセルを送信しました",
  nativeStatuses: {
    pending: "未開始",
    in_progress: "進行中",
    completed: "完了",
    failed: "失敗",
    cancelled: "キャンセル済み",
  },
  permissionScopes: {
    allow_once: "今回のみ許可",
    allow_always: "常に許可",
    reject_once: "今回のみ拒否",
    reject_always: "常に拒否",
  },
};
const fr: ChatCopy = {
  records: recordCopy("fr"),
  workSummary: {
    label: "Travail en cours",
    waiting: "En attente de votre réponse",
    pending: "À faire",
    inProgress: "En cours",
    completed: "Terminé",
  },
  activity: "Activité",
  systemPrompt: "Prompt système",
  settings: "Paramètres",
  close: "Fermer",
  message: "Message",
  connectionError: "Erreur de connexion lors de l’envoi de la demande.",
  signInRequired: "Connectez-vous pour ouvrir cette conversation.",
  identityReadError: "Impossible de charger vos informations de connexion.",
  serverRequestError:
    "Le serveur a rencontré une erreur en traitant la demande.",
  requestRejected: "Le serveur a refusé la demande.",
  send: "Envoyer",
  voice: {
    start: "Démarrer la conversation vocale",
    end: "Terminer la conversation vocale",
    mute: "Couper le micro",
    resume: "Activer le micro",
    connecting: "Connexion…",
    listening: "Conversation vocale",
    muted: "Micro coupé",
    resuming: "Activation du micro…",
    retry: "Réessayer",
    macMicrophoneHelp: "Autorisez l’accès au micro dans les réglages système.",
    errors: {
      busy: {
        title: "Appel en cours sur un autre appareil",
        help: "Terminez cet appel et réessayez.",
      },
      microphone: {
        title: "Accès au micro bloqué",
        help: "Autorisez l’accès au micro dans les réglages du navigateur et du système.",
      },
      microphoneMissing: {
        title: "Aucun micro détecté",
        help: "Branchez un micro ou un casque avec micro.",
      },
      microphoneUnavailable: {
        title: "Impossible d’activer le micro",
        help: "Vérifiez les réglages d’entrée audio.",
      },
      authentication: {
        title: "Authentification requise",
        help: "Reconnectez-vous pour appeler.",
      },
      unsupported: {
        title: "Cette connexion ne permet pas les appels",
        help: "Vous pouvez toujours envoyer un message.",
      },
      connection: {
        title: "Impossible de lancer l’appel",
        help: "Vérifiez votre connexion réseau et réessayez.",
      },
      interrupted: {
        title: "Appel interrompu",
        help: "Vérifiez votre connexion réseau.",
      },
    },
  },
  you: "Vous",
  latest: "Aller aux derniers messages",
  scrollDown: "Aller en bas",
  newMessages: "Voir les nouveaux messages",
  collapseSidebar: "Réduire la barre latérale",
  expandSidebar: "Développer la barre latérale",
  menu: "Agents et conversations",
  detail: "Détails de l’agent",
  idle: "Disponible",
  working: "Travail en cours",
  thinking: "Réflexion en cours",
  usingComputer: "Utilisation de l’ordinateur",
  composing: "Rédaction en cours",
  usingExternalTool: "Utilisation d’un outil externe",
  usingIntegration: (name) => `Utilisation de ${name}`,
  requiresAction: "En attente de votre réponse",
  unavailable: "Vérifier la connexion à {harness}",
  notStarted: "Envoyez un message pour commencer",
  authenticationRequired: "Authentification Codex requise",
  authenticationRequiredDetail:
    "Aucune authentification Codex n’est sélectionnée pour cet agent.",
  computerStartRequestError:
    "Erreur de la demande de démarrage de l’ordinateur",
  codexExecutableMissingDetail:
    "L’exécutable Codex est introuvable à l’emplacement configuré sur l’ordinateur.",
  codexSpawnFailedDetail:
    "L’ordinateur n’a pas pu démarrer le processus Codex.",
  starting: "{harness} en cours d’exécution",
  startFailed: "Échec du démarrage de {harness}",
  sourceUnavailable: "Impossible d’ouvrir la conversation {harness}",
  retirementUnknown: "Impossible de préparer la conversation {harness}",
  sourceUnavailableDetail:
    "Codex n’a pas pu préparer les données nécessaires pour reprendre cette conversation.",
  authenticationSettings: "Configurer l’authentification Codex",
  stop: "Arrêter le travail",
  empty: "Sur quoi allons-nous travailler aujourd’hui ?",
  input: "Envoyer un message",
  codex: "Codex",
  loading: "Chargement de la conversation…",
  error: "Impossible d’actualiser la conversation",
  recordsError: "Impossible de charger l’historique de la conversation.",
  activityRefreshError: "Impossible d’actualiser l’état du travail.",
  retry: "Relire",
  deliveryUnconfirmed:
    "Envoi non confirmé. Vous pouvez écrire un nouveau message tout en gardant le précédent dans la discussion.",
  setAside: "Mettre de côté",
  deliveryFailed: "Échec de l’envoi",
  deliveryWarning:
    "Ce message a peut-être été envoyé. Consultez l’historique de la conversation.",
  retryMessage: "Renvoyer",
  deleteMessage: "Supprimer",
  deletingMessage: "Suppression…",
  older: "Charger les anciens éléments",
  history: "Historique complet",
  plan: "Plan actuel",
  execution: "Travail de l’agent",
  tools: "Activité des outils",
  toolInput: "Entrée de l’outil",
  toolOutput: "Sortie de l’outil",
  thought: "Raisonnement",
  terminal: "Terminal",
  notice: "Notification",
  permission: "Autorisation",
  question: "Question",
  answer: "Envoyer les réponses",
  characters: "Caractères",
  items: "Éléments",
  pattern: "Motif",
  format: "Format",
  cancel: "Annuler",
  decline: "Décliner",
  yes: "Oui",
  no: "Non",
  optional: "Facultatif",
  required: "Obligatoire",
  include: "Répondre",
  omitted: "Sans réponse",
  emptyValue: "Réponse vide",
  selected: "Sélectionné",
  invalid: "Vérifiez cette réponse",
  unsupported: "Cette demande ne peut pas recevoir de réponse",
  accepted: "Accepté",
  preparing: "Préparation",
  inserted: "Transmis à l’agent",
  steered: "Instruction transmise au travail en cours",
  failed: "Échec de transmission",
  sending: "Envoi…",
  delivered: "Réponse transmise",
  rejected: "Réponse rejetée",
  pending: "Arrêt demandé",
  selectPermission: "Choisissez une option d’autorisation.",
  submitting: "Envoi de la demande d’arrêt…",
  stopRejected: "La demande d’arrêt a été refusée.",
  published: "Annulation transmise",
  nativeStatuses: {
    pending: "Pas encore commencé",
    in_progress: "En cours",
    completed: "Terminé",
    failed: "Échec",
    cancelled: "Annulé",
  },
  permissionScopes: {
    allow_once: "Autoriser une fois",
    allow_always: "Toujours autoriser",
    reject_once: "Refuser une fois",
    reject_always: "Toujours refuser",
  },
};
export function requestErrorLabel(copy: ChatCopy, error: RequestError): string {
  switch (error) {
    case "connection":
      return copy.connectionError;
    case "rejected":
      return copy.requestRejected;
    case "server":
      return copy.serverRequestError;
  }
}

export function chatCopy(locale: string): ChatCopy {
  return locale.startsWith("ko")
    ? ko
    : locale.startsWith("ja")
      ? ja
      : locale.startsWith("fr")
        ? fr
        : en;
}
export function activityStatus(
  copy: ChatCopy,
  activity: ConversationActivity,
): string {
  return copy[activity].replace("{harness}", copy.codex);
}
export function chatProgressStatus(
  copy: ChatCopy,
  progress: import("@chapchoo/web-core/conversation-types").ChatProgress,
): string {
  switch (progress.kind) {
    case "thinking":
      return copy.thinking;
    case "computer":
      return copy.usingComputer;
    case "writing":
      return copy.composing;
    case "otherBuiltin":
      return copy.working;
    case "github":
      return copy.usingIntegration("GitHub");
    case "external":
      return progress.displayName
        ? copy.usingIntegration(progress.displayName)
        : copy.usingExternalTool;
  }
}
export function preparationStatus(
  copy: ChatCopy,
  preparation?: InputPreparation,
): string | null {
  if (preparation?.type === "preparing") {
    return activityStatus(copy, "starting");
  }
  if (preparation?.type !== "failed") {
    return null;
  }
  return activityStatus(
    copy,
    preparation.reason === "sourceUnavailable"
      ? "sourceUnavailable"
      : preparation.reason === "retirementUnknown"
        ? "retirementUnknown"
        : "startFailed",
  );
}
export function inputStatus(
  copy: ChatCopy,
  input: Pick<RetainedInputView, "observation" | "preparation">,
): string {
  if (input.preparation?.type === "failed") {
    return (
      preparationStatus(copy, input.preparation) ?? copy[input.observation]
    );
  }
  // The retained admission is a fact even when no active owner is observed.
  return copy[input.observation];
}
export function nativeStatus(copy: ChatCopy, status: string): string {
  return Object.hasOwn(copy.nativeStatuses, status)
    ? (copy.nativeStatuses[status] ?? status)
    : status;
}
export function permissionScope(copy: ChatCopy, scope: string): string {
  return Object.hasOwn(copy.permissionScopes, scope)
    ? (copy.permissionScopes[scope] ?? scope)
    : scope;
}
