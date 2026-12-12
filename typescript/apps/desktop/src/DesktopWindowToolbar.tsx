import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import { UnstyledButton } from "@mantine/core";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useRef } from "react";
import styles from "./desktop.module.css";
import type { ReactElement } from "react";

interface ToolbarMetrics {
  leading: number;
  center: number;
  height: number;
}

export function DesktopWindowToolbar({
  sidebarOpen,
  title,
  toggleSidebar,
}: {
  sidebarOpen: boolean;
  title?: string;
  toggleSidebar: () => void;
}): ReactElement {
  const header = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const shell = header.current?.parentElement;
    if (!shell || !isTauri()) return;

    let generation = 0;
    function layout(surface: HTMLElement): void {
      const requested = ++generation;
      void invoke<ToolbarMetrics>("desktop_toolbar")
        .then(({ height, leading, center }) => {
          if (requested !== generation) return;
          document.documentElement.style.setProperty(
            "--desktop-header-height",
            height + "px",
          );
          surface.style.setProperty(
            "--desktop-control-leading",
            leading + "px",
          );
          surface.style.setProperty("--desktop-control-center", center + "px");
        })
        .catch(() => {});
    }
    const measure = (): void => layout(shell);
    window.addEventListener("resize", measure);
    window.addEventListener("focus", measure);
    measure();
    return (): void => {
      generation += 1;
      window.removeEventListener("resize", measure);
      window.removeEventListener("focus", measure);
      document.documentElement.style.removeProperty("--desktop-header-height");
    };
  }, []);

  return (
    <>
      <div className={styles.windowHeader} ref={header}>
        <UnstyledButton
          className={styles.sidebarToggle}
          aria-label={sidebarOpen ? "Hide sidebar" : "Show sidebar"}
          aria-controls="desktop-sidebar"
          aria-expanded={sidebarOpen}
          onClick={toggleSidebar}
        >
          <NavigationIcon name="sidebar" size="sm" />
        </UnstyledButton>
        <div
          className={styles.drag}
          data-tauri-drag-region
          aria-hidden="true"
        />
      </div>
      {title && (
        <h1 id="desktop-window-title" className={styles.windowTitle}>
          {title}
        </h1>
      )}
    </>
  );
}
