import type { ReactElement } from "react";

/** Compact status/action icons shared by outgoing-message review states. */
export function OutgoingIcon({
  kind,
}: {
  kind: "error" | "send" | "failure" | "expand" | "delete";
}): ReactElement {
  const paths = {
    error: "M12 8v4m0 4h.01M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z",
    send: "M12 20V4M5 11l7-7 7 7",
    expand: "M6 9l6 6 6-6",
    failure:
      "M12 1a11 11 0 1 1 0 22 11 11 0 0 1 0-22ZM11 5v9h2V5ZM11 16v2h2v-2Z",
    delete: "M4 7h16M10 11v6m4-6v6M6 7l1 13h10l1-13M9 7V4h6v3",
  };
  return (
    <svg
      width="1.125rem"
      height="1.125rem"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {kind === "failure" ? (
        <path
          d={paths.failure}
          fillRule="evenodd"
          fill="currentColor"
          stroke="none"
        />
      ) : (
        <path d={paths[kind]} />
      )}
    </svg>
  );
}
