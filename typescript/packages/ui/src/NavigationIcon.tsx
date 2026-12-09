import { rem } from "@mantine/core";
import classes from "./NavigationIcon.module.css";
import type { ReactElement } from "react";

export interface NavigationIconProps {
  name:
    | "personal"
    | "monitor"
    | "profile"
    | "team"
    | "admin"
    | "down"
    | "back"
    | "forward"
    | "add"
    | "edit"
    | "shuffle"
    | "start"
    | "stop"
    | "restart"
    | "info"
    | "check"
    | "agents"
    | "sidebar"
    | "settings"
    | "connections"
    | "cloud"
    | "mail";
  size?: "sm" | "md";
  className?: string;
}
/** Decorative navigation geometry; the containing control supplies its accessible name. */
export function NavigationIcon({
  name,
  size = "md",
  className,
}: NavigationIconProps): ReactElement {
  const extent = rem(size === "sm" ? 16 : 20);
  return (
    <svg
      className={[classes.icon, className].filter(Boolean).join(" ")}
      width={extent}
      height={extent}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.65"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {name === "personal" ? (
        <path d="m3 11 9-8 9 8M5 10v11h14V10M9 21v-7h6v7" />
      ) : name === "monitor" ? (
        <>
          <rect x="3" y="4" width="18" height="13" rx="2" />
          <path d="M8 21h8M12 17v4" />
        </>
      ) : name === "profile" ? (
        <>
          <circle cx="12" cy="8" r="3.5" />
          <path d="M4.5 21v-2a7.5 7.5 0 0 1 15 0v2" />
        </>
      ) : name === "team" ? (
        <>
          <circle cx="9" cy="8" r="3" />
          <path d="M2 21v-2a7 7 0 0 1 14 0v2M16 5a3 3 0 0 1 0 6M22 21v-2a7 7 0 0 0-4-6" />
        </>
      ) : name === "admin" ? (
        <>
          <path d="M12 3 4.5 6v5c0 5 3 8 7.5 10 4.5-2 7.5-5 7.5-10V6Z" />
          <path d="m8.5 12 2.5 2.5 4.5-5" />
        </>
      ) : name === "down" ? (
        <path d="m6 9 6 6 6-6" />
      ) : name === "back" ? (
        <path d="m14 6-6 6 6 6" />
      ) : name === "forward" ? (
        <path d="m10 6 6 6-6 6" />
      ) : name === "edit" ? (
        <path d="m16 3 5 5-12 12-6 1 1-6zM14 5l5 5" />
      ) : name === "shuffle" ? (
        <path d="M3 6h3l12 12h3M17 14l4 4-4 4M3 18h3l4-4M14 10l4-4h3M17 2l4 4-4 4" />
      ) : name === "start" ? (
        <path d="m8 5 11 7-11 7z" />
      ) : name === "stop" ? (
        <rect x="6" y="6" width="12" height="12" rx="2" />
      ) : name === "restart" ? (
        <path d="M20 11a8 8 0 1 0-2 6M20 4v7h-7" />
      ) : name === "info" ? (
        <>
          <circle cx="12" cy="12" r="9" />
          <path d="M12 11v6M12 7h.01" />
        </>
      ) : name === "check" ? (
        <path d="m5 12 4 4L19 6" />
      ) : name === "agents" ? (
        <>
          <rect x="3" y="3" width="7" height="7" rx="2" />
          <rect x="14" y="3" width="7" height="7" rx="2" />
          <rect x="3" y="14" width="7" height="7" rx="2" />
          <rect x="14" y="14" width="7" height="7" rx="2" />
        </>
      ) : name === "sidebar" ? (
        <>
          <rect x="3" y="4" width="18" height="16" rx="3" />
          <path d="M9 4v16" />
        </>
      ) : name === "settings" ? (
        <>
          <path d="M10 3h4l.55 2.6a7 7 0 0 1 1.58.91l2.52-.83 2 3.46-1.98 1.77a7 7 0 0 1 0 2.18l1.98 1.77-2 3.46-2.52-.83a7 7 0 0 1-1.58.91L14 21h-4l-.55-2.6a7 7 0 0 1-1.58-.91l-2.52.83-2-3.46 1.98-1.77a7 7 0 0 1 0-2.18L3.35 9.14l2-3.46 2.52.83a7 7 0 0 1 1.58-.91Z" />
          <circle cx="12" cy="12" r="3" />
        </>
      ) : name === "cloud" ? (
        <path d="M6 19h12a5 5 0 0 0 .4-10A7 7 0 0 0 5 8.5 5.3 5.3 0 0 0 6 19Z" />
      ) : name === "connections" ? (
        <path
          d="m9 15 6-6M8 16l-1 1a4 4 0 0 1-6-6l4-4a4 4 0 0 1 6 0M16 8l1-1a4 4 0 0 1 6 6l-4 4a4 4 0 0 1-6 0"
          transform="translate(1 1) scale(.9)"
        />
      ) : name === "mail" ? (
        <>
          <rect x="3" y="5" width="18" height="14" rx="3" />
          <path d="m3 7 9 6 9-6" />
        </>
      ) : (
        <path d="M12 5v14M5 12h14" />
      )}
    </svg>
  );
}
