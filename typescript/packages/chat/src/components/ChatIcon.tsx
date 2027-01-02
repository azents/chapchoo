import type { ReactElement } from "react";

const paths = {
  offline:
    "M2 2l20 20M2 9a16 16 0 0 1 4-2M11 5a16 16 0 0 1 11 4M5 13a11 11 0 0 1 5-2M16 11l3 2M9 17a5 5 0 0 1 6 0M12 20h.01",
  waveform: "M3 10v4m4.5-8v12M12 3v18m4.5-14v10m4.5-7v4",
  quietWaveform: "M3 12h.01m4.5 0h.01m4.5 0h.01m4.5 0h.01m4.5 0h.01",
  microphone:
    "M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0V5Zm-4 5v1a7 7 0 0 0 14 0v-1m-7 8v4m-3 0h6",
  microphoneOff:
    "m3 3 18 18M15 11V5a3 3 0 0 0-5.8-1M9 9v2a3 3 0 0 0 5 2M5 10v1a7 7 0 0 0 12 5m2-4v-2m-7 8v4m-3 0h6",
  close: "m6 6 12 12M18 6 6 18",
  plus: "M12 5v14M5 12h14",
  arrow: "M12 19V5m-6 6 6-6 6 6",
  menu: "M4 6h16M4 12h16M4 18h16",
  chevron: "m9 5 7 7-7 7",
  chevronLeft: "m15 5-7 7 7 7",
  chat: "M20 11a8 8 0 0 1-8 8H4l1-5a8 8 0 1 1 15-3Z",
  activity: "M3 12h4l3-7 4 14 3-7h4",
  error: "M12 8v4m0 4h.01M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z",
  check: "m5 12 4 4L19 6",
  more: "M5 12h.01M12 12h.01M19 12h.01",
  stop: "M6 6h12v12H6Z",
  sun: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M12 2v2m0 16v2M2 12h2m16 0h2",
};
export function ChatIcon({ name }: { name: keyof typeof paths }): ReactElement {
  return (
    <svg
      width="1.25rem"
      height="1.25rem"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={paths[name]} />
    </svg>
  );
}
