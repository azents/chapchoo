const messages: Record<string, [string, string, string]> = {
  Actions: ["작업", "操作", "Actions"],
  "Activity identity": [
    "활동 계정",
    "操作するアカウント",
    "Identité sur GitHub",
  ],
  "App name": ["앱 이름", "アプリ名", "Nom de l’app"],
  "App private key": ["앱 비공개 키", "アプリの秘密鍵", "Clé privée de l’app"],
  Back: ["이전", "戻る", "Retour"],
  Cancel: ["취소", "キャンセル", "Annuler"],
  "Change account": ["계정 변경", "アカウントを変更", "Changer de compte"],
  "Change permissions": ["권한 변경", "権限を変更", "Modifier les droits"],
  "Change repositories": [
    "저장소 변경",
    "リポジトリを変更",
    "Modifier les dépôts",
  ],
  "Choose repositories": [
    "저장소 선택",
    "リポジトリを選択",
    "Choisir les dépôts",
  ],
  "Client ID": ["클라이언트 ID", "クライアントID", "ID client"],
  "Client secret": [
    "클라이언트 시크릿",
    "クライアントシークレット",
    "Secret client",
  ],
  Close: ["닫기", "閉じる", "Fermer"],
  "Code, commits and releases": [
    "코드, 커밋, 릴리스",
    "コード、コミット、リリース",
    "Code, commits et versions",
  ],
  "Computer authentication": [
    "컴퓨터 인증",
    "コンピュータ認証",
    "Authentification sur l’ordinateur",
  ],
  "Connect GitHub": ["GitHub 연결", "GitHubに接続", "Connecter GitHub"],
  Contents: ["콘텐츠", "コンテンツ", "Contenus"],
  "Could not check GitHub sign-in. Start again or check your connection.": [
    "GitHub 로그인을 확인할 수 없습니다. 다시 시작하거나 연결을 확인하세요.",
    "GitHubログインを確認できません。やり直すか接続を確認してください。",
    "Connexion GitHub non vérifiée. Réessayez ou vérifiez le réseau.",
  ],
  "Could not disconnect GitHub. Try again.": [
    "GitHub 연결을 해제하지 못했습니다. 다시 시도하세요.",
    "GitHubとの接続を解除できません。再試行してください。",
    "Échec de la déconnexion de GitHub. Réessayez.",
  ],
  "Could not load GitHub Apps.": [
    "GitHub 앱을 불러오지 못했습니다.",
    "GitHubアプリを読み込めません。",
    "Impossible de charger les apps GitHub.",
  ],
  "Could not load GitHub Apps. Switch connection scope or try again.": [
    "GitHub 앱을 불러오지 못했습니다. 연결 범위를 바꾸거나 다시 시도하세요.",
    "GitHubアプリを読み込めません。接続範囲を変えるか再試行してください。",
    "Apps GitHub indisponibles. Changez de périmètre ou réessayez.",
  ],
  "Could not load GitHub access. Check the selected account and try again.": [
    "GitHub 권한을 불러오지 못했습니다. 계정을 확인하고 다시 시도하세요.",
    "GitHubの権限を取得できません。アカウントを確認して再試行してください。",
    "Accès GitHub indisponible. Vérifiez le compte et réessayez.",
  ],
  "Could not load accounts for this GitHub App.": [
    "이 GitHub 앱의 계정을 불러올 수 없습니다.",
    "このGitHubアプリのアカウントを読み込めません。",
    "Impossible de charger les comptes de cette app GitHub.",
  ],
  "Could not load more accounts for this GitHub App.": [
    "추가 계정을 불러오지 못했습니다.",
    "残りのアカウントを読み込めません。",
    "Impossible de charger les autres comptes.",
  ],
  "Could not load saved access tokens.": [
    "저장한 토큰을 불러오지 못했습니다.",
    "保存済みトークンを読み込めません。",
    "Impossible de charger les jetons enregistrés.",
  ],
  "Could not load saved accounts.": [
    "저장한 계정을 불러오지 못했습니다.",
    "保存済みアカウントを読み込めません。",
    "Impossible de charger les comptes enregistrés.",
  ],
  "Could not load the GitHub connection.": [
    "GitHub 연결 정보를 불러오지 못했습니다.",
    "GitHubの接続情報を取得できません。",
    "Impossible de charger la connexion GitHub.",
  ],
  "Could not load the GitHub connection. Try again.": [
    "GitHub 연결 정보를 불러오지 못했습니다. 다시 시도하세요.",
    "GitHubの接続情報を取得できません。再試行してください。",
    "Impossible de charger la connexion GitHub. Réessayez.",
  ],
  "Could not register the app. Check the credentials and your Team role.": [
    "앱을 등록하지 못했습니다. 인증 정보와 팀 역할을 확인하세요.",
    "アプリを登録できません。認証情報とチームの役割を確認してください。",
    "Échec de l’enregistrement. Vérifiez vos identifiants et votre rôle.",
  ],
  "Could not save Computer authentication. Refresh the connection and try again.":
    [
      "컴퓨터 인증을 저장하지 못했습니다. 연결을 새로고침하고 다시 시도하세요.",
      "コンピュータ認証を保存できません。接続を更新して再試行してください。",
      "Authentification non enregistrée. Actualisez la connexion et réessayez.",
    ],
  "Could not save the connection. Check your GitHub access and try again.": [
    "연결을 저장하지 못했습니다. GitHub 권한을 확인하고 다시 시도하세요.",
    "接続を保存できません。GitHubの権限を確認して再試行してください。",
    "Connexion non enregistrée. Vérifiez vos droits GitHub et réessayez.",
  ],
  "Could not start GitHub sign-in. Confirm that the app has device flow enabled.":
    [
      "GitHub 로그인을 시작하지 못했습니다. 앱의 기기 인증 설정을 확인하세요.",
      "GitHubログインを開始できません。アプリのデバイスフロー設定を確認してください。",
      "Connexion impossible. Vérifiez que le flux d’appareil est activé dans l’app GitHub.",
    ],
  "Could not verify this personal access token. Check it in GitHub and try again.":
    [
      "개인 액세스 토큰을 검증하지 못했습니다. GitHub에서 확인하고 다시 시도하세요.",
      "個人用トークンを検証できません。GitHubで確認して再試行してください。",
      "Jeton personnel non validé. Vérifiez-le sur GitHub et réessayez.",
    ],
  "Create and edit discussions and comments": [
    "토론과 댓글 작성 및 수정",
    "ディスカッションとコメントの作成・編集",
    "Créer et modifier les discussions et commentaires",
  ],
  "Delete files, merge PRs and publish releases": [
    "파일 삭제, PR 병합, 릴리스 게시",
    "ファイルの削除、PRのマージ、リリースの公開",
    "Supprimer des fichiers, fusionner des PR et publier des versions",
  ],
  Disconnect: ["연결 해제", "接続を解除", "Déconnecter"],
  "Disconnect GitHub": [
    "GitHub 연결 해제",
    "GitHubとの接続を解除",
    "Déconnecter GitHub",
  ],
  "Disconnect GitHub?": [
    "GitHub 연결을 해제할까요?",
    "GitHubとの接続を解除しますか？",
    "Déconnecter GitHub ?",
  ],
  Discussions: ["토론", "ディスカッション", "Discussions"],
  "Discussions and comments": [
    "토론과 댓글",
    "ディスカッションとコメント",
    "Discussions et commentaires",
  ],
  "Edit and close issues, add comments": [
    "이슈 수정·종료 및 댓글 작성",
    "課題の編集・終了、コメントの追加",
    "Modifier et fermer les tickets, commenter",
  ],
  "Existing token permissions": [
    "기존 토큰 권한 사용",
    "既存のトークン権限を使用",
    "Droits du jeton existant",
  ],
  "Find available GitHub access": [
    "GitHub 권한 확인",
    "GitHubの権限を確認",
    "Vérifier les accès GitHub",
  ],
  "Git, GitHub CLI, and other programs run by this agent can use the credential.":
    [
      "Git과 GitHub CLI(gh), 에이전트가 실행하는 다른 프로그램도 이 인증 정보를 사용할 수 있습니다.",
      "Git、GitHub CLI（gh）のほか、エージェントが実行するプログラムもこの認証情報を利用できます。",
      "Git, GitHub CLI (gh) et les autres programmes lancés par l’agent pourront utiliser ces identifiants.",
    ],
  GitHub: ["GitHub", "GitHub", "GitHub"],
  "GitHub App": ["GitHub App", "GitHub App", "GitHub App"],
  "GitHub App ID": ["GitHub 앱 ID", "GitHubアプリID", "ID de l’app GitHub"],
  "GitHub App installation": [
    "GitHub 앱 설치 인증",
    "GitHubアプリのインストール認証",
    "Installation de l’app GitHub",
  ],
  "GitHub App sign-in": [
    "GitHub 앱 로그인",
    "GitHubアプリでログイン",
    "Connexion via l’app GitHub",
  ],
  "GitHub account": ["GitHub 계정", "GitHubアカウント", "Compte GitHub"],
  "GitHub installation": [
    "GitHub 앱 설치 대상",
    "GitHubアプリのインストール先",
    "Installation GitHub",
  ],
  "GitHub limits a user connection to both the app and your own access. The permission choices show the app’s limits. GitHub checks your repository access when you save.":
    [
      "앱과 내 계정에 공통으로 허용된 권한만 사용합니다. 아래에는 앱의 권한이 표시되며, 저장할 때 내 저장소 권한을 확인합니다.",
      "アプリと自分の両方に許可された範囲で操作します。アプリの権限を表示し、保存時に自分のアクセス権を確認します。",
      "Seuls les droits communs à l’app et à votre compte s’appliquent. Les droits affichés sont ceux de l’app. GitHub vérifie vos accès à l’enregistrement.",
    ],
  "GitHub sign-in ended. Start a new sign-in to connect this account.": [
    "GitHub 로그인이 종료됐습니다. 계정을 연결하려면 다시 로그인하세요.",
    "GitHubログインが終了しました。再度ログインしてください。",
    "Connexion GitHub terminée. Reconnectez-vous pour associer ce compte.",
  ],
  "GitHub tools": ["GitHub 도구", "GitHubツール", "Outils GitHub"],
  "How should this agent act on GitHub?": [
    "에이전트가 GitHub에서 어떤 계정으로 활동할까요?",
    "GitHubでどのアカウントを使いますか？",
    "Quel compte l’agent doit-il utiliser sur GitHub ?",
  ],
  Issues: ["이슈", "課題", "Tickets"],
  "Issues and comments": [
    "이슈와 댓글",
    "課題とコメント",
    "Tickets et commentaires",
  ],
  "Load more GitHub accounts": [
    "GitHub 계정 더 보기",
    "GitHubアカウントをさらに表示",
    "Plus de comptes GitHub",
  ],
  "Load more accounts": [
    "계정 더 보기",
    "アカウントをさらに表示",
    "Plus de comptes",
  ],
  "Load more apps": ["앱 더 보기", "アプリをさらに表示", "Plus d’apps"],
  "Manage GitHub": ["GitHub 관리", "GitHubを管理", "Gérer GitHub"],
  "More installations": [
    "설치 대상 더 보기",
    "インストール先をさらに表示",
    "Plus d’installations",
  ],
  "More repositories": [
    "저장소 더 보기",
    "リポジトリをさらに表示",
    "Plus de dépôts",
  ],
  "New personal access token": [
    "새 개인 액세스 토큰",
    "新しい個人用アクセストークン",
    "Nouveau jeton d’accès personnel",
  ],
  "No access": ["허용 안 함", "許可しない", "Aucun accès"],
  "No repositories found": [
    "검색된 저장소가 없습니다.",
    "該当するリポジトリがありません",
    "Aucun dépôt trouvé",
  ],
  "Open GitHub to enter the code": [
    "GitHub에서 코드 입력",
    "GitHubでコードを入力",
    "Saisir le code sur GitHub",
  ],
  "Open PRs and submit reviews": [
    "PR 작성 및 리뷰 제출",
    "PRの作成とレビューの送信",
    "Créer des PR et envoyer des revues",
  ],
  "Paste the GitHub App PEM key. This connection belongs to this agent.": [
    "GitHub 앱의 PEM 키를 붙여넣으세요. 이 연결은 이 에이전트만 사용합니다.",
    "GitHubアプリのPEM鍵を貼り付けてください。このエージェント専用の接続です。",
    "Collez la clé PEM de l’app GitHub. Cette connexion est réservée à cet agent.",
  ],
  "Personal GitHub App · OAuth": [
    "개인 GitHub 앱 · OAuth",
    "個人用GitHubアプリ · OAuth",
    "App GitHub personnelle · OAuth",
  ],
  "Personal access token": [
    "개인 액세스 토큰",
    "個人用アクセストークン",
    "Jeton d’accès personnel",
  ],
  "Pull requests": ["풀 리퀘스트", "プルリクエスト", "Pull requests"],
  "Pull requests and reviews": ["PR과 리뷰", "PRとレビュー", "PR et revues"],
  Read: ["읽기", "読み取り", "Lecture"],
  "Read and write": ["읽기·쓰기", "読み書き", "Lecture et écriture"],
  "Register a GitHub App": [
    "GitHub 앱 등록",
    "GitHubアプリを登録",
    "Enregistrer une app GitHub",
  ],
  Repositories: ["저장소", "リポジトリ", "Dépôts"],
  Retry: ["다시 시도", "再試行", "Réessayer"],
  "Review connection": ["연결 확인", "接続を確認", "Vérifier la connexion"],
  "Run and rerun workflows": [
    "워크플로 실행 및 재실행",
    "ワークフローの実行と再実行",
    "Lancer et relancer les workflows",
  ],
  "Save GitHub connection": [
    "GitHub 연결 저장",
    "GitHub接続を保存",
    "Enregistrer la connexion GitHub",
  ],
  "Save app": ["앱 저장", "アプリを保存", "Enregistrer l’app"],
  "Saved GitHub account": [
    "저장된 GitHub 계정",
    "保存済みのGitHubアカウント",
    "Compte GitHub enregistré",
  ],
  "Saved. Applies before the next task when the Computer is ready.": [
    "저장했습니다. 컴퓨터가 준비되면 다음 작업 전에 적용됩니다.",
    "保存しました。コンピュータの準備が整い次第、次の作業前に適用されます。",
    "Enregistré. La modification prendra effet avant la prochaine tâche dès que l’ordinateur sera prêt.",
  ],
  "Search code, manage issues and review pull requests": [
    "코드 검색, 이슈 관리, PR 리뷰 등",
    "コード検索、課題管理、PRレビューなど",
    "Recherche de code, gestion des tickets et revue de PR",
  ],
  "Search repositories": [
    "저장소 검색",
    "リポジトリを検索",
    "Rechercher un dépôt",
  ],
  Selected: ["선택됨", "選択済み", "Sélection"],
  "Show private key": [
    "비공개 키 표시",
    "秘密鍵を表示",
    "Afficher la clé privée",
  ],
  "Sign in again": ["다시 로그인", "再ログイン", "Se reconnecter"],
  "Sign in to GitHub": [
    "GitHub 로그인",
    "GitHubにログイン",
    "Se connecter à GitHub",
  ],
  "Sign-in required": [
    "로그인이 필요해요",
    "ログインが必要です",
    "Authentification requise",
  ],
  "Sign-in succeeded. Reopen the GitHub App to refresh its accounts.": [
    "로그인했습니다. 계정을 새로고침하려면 GitHub 앱을 다시 여세요.",
    "ログインしました。GitHubアプリを開き直してアカウントを更新してください。",
    "Connexion réussie. Rouvrez l’app GitHub pour actualiser les comptes.",
  ],
  "Team GitHub App · OAuth": [
    "팀 GitHub 앱 · OAuth",
    "チームのGitHubアプリ · OAuth",
    "App GitHub d’équipe · OAuth",
  ],
  "The agent acts as a GitHub bot": [
    "에이전트가 GitHub 봇으로 활동합니다.",
    "エージェントはGitHubボットとして操作します。",
    "L’agent agit en tant que bot GitHub.",
  ],
  "The agent acts as you": [
    "에이전트가 내 계정으로 활동합니다.",
    "エージェントはあなたのアカウントで操作します。",
    "L’agent agit en votre nom.",
  ],
  "The agent receives the permissions already granted to this token. To change access, edit or replace the token in GitHub.":
    [
      "이 토큰의 기존 권한을 사용합니다. 범위를 바꾸려면 GitHub에서 토큰을 수정하거나 교체하세요.",
      "既存のトークン権限を使います。範囲の変更はGitHubでトークンを編集または交換してください。",
      "Les droits du jeton s’appliquent. Pour les changer, modifiez ou remplacez le jeton sur GitHub.",
    ],
  "The agent uses the permissions and repositories granted by the token.": [
    "이 토큰이 허용한 저장소와 권한을 그대로 사용합니다.",
    "トークンに許可されたリポジトリと権限をそのまま使用します。",
    "L’agent utilise les dépôts et les droits accordés au jeton.",
  ],
  "Token permissions": ["토큰 권한", "トークンの権限", "Droits du jeton"],
  "Use GitHub authentication on this Computer": [
    "컴퓨터에서 GitHub 인증 사용",
    "コンピュータでGitHub認証を使用",
    "Utiliser l’authentification GitHub sur l’ordinateur",
  ],
  "Verify access token": [
    "액세스 토큰 검증",
    "アクセストークンを検証",
    "Vérifier le jeton d’accès",
  ],
  "Workflow runs and logs": [
    "워크플로 실행 기록과 로그",
    "ワークフローの実行履歴とログ",
    "Exécutions et journaux des workflows",
  ],
};
export function githubCopy(locale: string) {
  const language = locale.split("-")[0];
  const index =
    language === "ko"
      ? 0
      : language === "ja"
        ? 1
        : language === "fr"
          ? 2
          : undefined;
  return (message: string) =>
    index === undefined ? message : (messages[message]?.[index] ?? message);
}
