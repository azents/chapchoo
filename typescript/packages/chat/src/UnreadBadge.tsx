import { notificationCopy } from "./notificationCopy";
import styles from "./UnreadBadge.module.css";
import type { ReactElement } from "react";

export function UnreadBadge({
  count,
  muted = false,
  locale,
}: {
  count: bigint;
  muted?: boolean;
  locale: string;
}): ReactElement | null {
  if (count <= 0n) return null;
  const copy = notificationCopy(locale);
  return (
    <span className={styles.badge} data-muted={muted || undefined}>
      <span aria-hidden="true">
        {new Intl.NumberFormat(locale).format(count)}
      </span>
      <span className={styles.label}>
        {muted ? `${copy.count(count)}, ${copy.muted}` : copy.count(count)}
      </span>
    </span>
  );
}
