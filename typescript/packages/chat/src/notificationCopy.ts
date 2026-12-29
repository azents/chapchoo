const phrases = {
  en: {
    readBoundary: "Read up to here",
    mute: "Mute notifications",
    unmute: "Unmute notifications",
    muted: "Notifications muted",
    menu: "Agent actions",
    settings: "Execution settings",
    one: "new message",
    other: "new messages",
  },
  ko: {
    readBoundary: "여기까지 읽었습니다",
    mute: "알림 끄기",
    unmute: "알림 켜기",
    muted: "알림 꺼짐",
    menu: "에이전트 메뉴",
    settings: "실행 설정",
    one: "",
    other: "",
  },
  ja: {
    readBoundary: "ここまで既読",
    mute: "通知をオフ",
    unmute: "通知をオン",
    muted: "通知オフ",
    menu: "エージェントメニュー",
    settings: "実行設定",
    one: "",
    other: "",
  },
  fr: {
    readBoundary: "Lu jusqu’ici",
    mute: "Couper les notifications",
    unmute: "Réactiver les notifications",
    muted: "Notifications coupées",
    menu: "Actions de l’agent",
    settings: "Paramètres d’exécution",
    one: "nouveau message",
    other: "nouveaux messages",
  },
};

type NotificationCopy = Omit<typeof phrases.en, "one" | "other"> & {
  count: (count: bigint) => string;
};

export function notificationCopy(locale: string): NotificationCopy {
  const language = locale.split("-")[0];
  const key =
    language === "ko" || language === "ja" || language === "fr"
      ? language
      : "en";
  const { one, other, ...copy } = phrases[key];
  return {
    ...copy,
    count: (count): string => {
      const value = new Intl.NumberFormat(locale).format(count);
      if (key === "ko") return `새 메시지 ${value}개`;
      if (key === "ja") return `新着メッセージ ${value}件`;
      const singular =
        new Intl.PluralRules(key).select(Number(count)) === "one";
      return `${value} ${singular ? one : other}`;
    },
  };
}
