import type { ToolKind } from "./recordPresentation";
export interface RecordCopy {
  noSummary: string;
  imageView: string;
  webSearch: string;
  contextCompaction: string;
  otherEvent: string;
  exitCode: string;
  turn: string;
  idle: string;
  started: string;
  interrupted: string;
  plan: string;
  newEvents: string;
  kinds: Record<ToolKind, string>;
  collapse: string;
  copy: string;
  copied: string;
  command: string;
  human: string;
  agent: string;
  output: string;
  publicationDetails: string;
  details: string;
}
const en: RecordCopy = {
  noSummary: "No summary",
  imageView: "Image viewed",
  webSearch: "Web search",
  contextCompaction: "Context compacted",
  otherEvent: "Other event",
  exitCode: "Exit code",
  turn: "Work",
  idle: "Idle",
  started: "Started",
  interrupted: "Interrupted",
  plan: "Plan",
  newEvents: "New events below",
  kinds: {
    read: "Read file",
    edit: "Edit file",
    delete: "Delete",
    move: "Move",
    search: "Search",
    execute: "Run command",
    think: "Think",
    fetch: "Fetch",
    switch_mode: "Change mode",
    other: "Tool",
  },
  collapse: "Collapse details",
  copy: "Copy",
  copied: "Copied",
  command: "Command",
  human: "Human",
  agent: "Agent",
  output: "Output",
  publicationDetails: "Message input and result",
  details: "Details",
};
const ko: RecordCopy = {
  noSummary: "요약 없음",
  imageView: "이미지 열람",
  webSearch: "웹 검색",
  contextCompaction: "대화 압축",
  otherEvent: "기타 기록",
  exitCode: "종료 코드",
  turn: "작업",
  idle: "대기 중",
  started: "시작",
  interrupted: "중단",
  plan: "계획",
  newEvents: "아래에 새 이벤트",
  kinds: {
    read: "파일 읽기",
    edit: "파일 수정",
    delete: "삭제",
    move: "이동",
    search: "검색",
    execute: "명령 실행",
    think: "생각",
    fetch: "외부 조회",
    switch_mode: "모드 변경",
    other: "도구",
  },
  collapse: "상세 접기",
  copy: "복사",
  copied: "복사됨",
  command: "실행한 명령",
  human: "사람",
  agent: "Agent",
  output: "모델 출력",
  publicationDetails: "메시지 입력과 결과",
  details: "상세",
};
const ja: RecordCopy = {
  noSummary: "要約なし",
  imageView: "画像表示",
  webSearch: "ウェブ検索",
  contextCompaction: "会話の圧縮",
  otherEvent: "その他の記録",
  exitCode: "終了コード",
  turn: "作業",
  idle: "待機中",
  started: "開始",
  interrupted: "中断",
  plan: "計画",
  newEvents: "下に新しいイベント",
  kinds: {
    read: "ファイルを読む",
    edit: "ファイルを編集",
    delete: "削除",
    move: "移動",
    search: "検索",
    execute: "コマンド実行",
    think: "思考",
    fetch: "外部取得",
    switch_mode: "モード変更",
    other: "ツール",
  },
  collapse: "詳細を閉じる",
  copy: "コピー",
  copied: "コピー済み",
  command: "コマンド",
  human: "ユーザー",
  agent: "Agent",
  output: "モデル出力",
  publicationDetails: "メッセージの入力と結果",
  details: "詳細",
};
const fr: RecordCopy = {
  noSummary: "Aucun résumé",
  imageView: "Image ouverte",
  webSearch: "Recherche web",
  contextCompaction: "Contexte condensé",
  otherEvent: "Autre événement",
  exitCode: "Code de sortie",
  turn: "Travail",
  idle: "En attente",
  started: "Début",
  interrupted: "Interruption",
  plan: "Plan",
  newEvents: "Nouveaux événements plus bas",
  kinds: {
    read: "Lire le fichier",
    edit: "Modifier le fichier",
    delete: "Supprimer",
    move: "Déplacer",
    search: "Rechercher",
    execute: "Exécuter",
    think: "Réfléchir",
    fetch: "Récupérer",
    switch_mode: "Changer de mode",
    other: "Outil",
  },
  collapse: "Replier les détails",
  copy: "Copier",
  copied: "Copié",
  command: "Commande",
  human: "Personne",
  agent: "Agent",
  output: "Sortie du modèle",
  publicationDetails: "Entrée du message et résultat",
  details: "Détails",
};
export function recordCopy(locale: string): RecordCopy {
  return locale.startsWith("ko")
    ? ko
    : locale.startsWith("ja")
      ? ja
      : locale.startsWith("fr")
        ? fr
        : en;
}
