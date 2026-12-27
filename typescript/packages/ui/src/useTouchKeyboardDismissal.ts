import { useWindowEvent } from "@mantine/hooks";
import { useRef } from "react";

/** Some touch browsers leave the editor focused when tapping non-focusable copy or whitespace. */
export function useTouchKeyboardDismissal(): void {
  const editor = useRef<HTMLElement | null>(null);
  useWindowEvent(
    "pointerdown",
    (event) => {
      editor.current = null;
      if (event.pointerType !== "touch" || !event.isPrimary) {
        return;
      }
      const active = document.activeElement;
      if (
        active instanceof HTMLElement &&
        (active.isContentEditable ||
          active instanceof HTMLTextAreaElement ||
          (active instanceof HTMLInputElement &&
            active.matches(":enabled:not([readonly])") &&
            [
              "text",
              "email",
              "password",
              "search",
              "tel",
              "url",
              "number",
            ].includes(active.type)))
      ) {
        editor.current = active;
      }
    },
    true,
  );
  useWindowEvent(
    "pointercancel",
    () => {
      editor.current = null;
    },
    true,
  );
  // Wait for a completed tap. Let controls, labels and composite editors manage their own focus.
  useWindowEvent(
    "click",
    (event) => {
      const original = editor.current;
      editor.current = null;
      if (
        !original ||
        event.detail === 0 ||
        original !== document.activeElement
      ) {
        return;
      }
      const target = event.target;
      if (
        !(target instanceof Element) ||
        original.contains(target) ||
        target.closest(
          'input, textarea, select, label, button, a, [contenteditable], [role="button"], [role="option"], [role="menuitem"]',
        )
      ) {
        return;
      }
      original.blur();
    },
    true,
  );
}
