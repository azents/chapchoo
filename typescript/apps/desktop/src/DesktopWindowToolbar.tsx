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

type RGB = [number, number, number];
const fadeDuration = 180;

function resolveColor(element: HTMLElement, token: string): RGB {
  const sample = document.createElement("span");
  sample.hidden = true;
  sample.style.color = "var(" + token + ")";
  element.append(sample);
  const resolved = getComputedStyle(sample).color;
  sample.remove();
  const channels = resolved.match(/[\d.]+/g)?.map(Number);
  return [
    (channels?.[0] ?? 0) / 255,
    (channels?.[1] ?? 0) / 255,
    (channels?.[2] ?? 0) / 255,
  ];
}

export function DesktopWindowToolbar({
  sidebarOpen,
  hasServerRail,
  toggleSidebar,
}: {
  sidebarOpen: boolean;
  hasServerRail: boolean;
  toggleSidebar: () => void;
}): ReactElement {
  const header = useRef<HTMLDivElement>(null);
  const lastOpacity = useRef(sidebarOpen ? 1 : 0);

  useEffect(() => {
    const shell = header.current?.parentElement;
    if (!shell || !isTauri()) return;
    const motion = window.matchMedia("(prefers-reduced-motion: reduce)");
    const transparency = window.matchMedia(
      "(prefers-reduced-transparency: reduce)",
    );
    const initial = lastOpacity.current;
    const target = sidebarOpen ? 1 : 0;
    const started = performance.now();
    let live = true;
    let frame = 0;
    let inFlight = false;
    let redraw = false;
    let navigationColor = resolveColor(shell, "--chapchoo-color-navigation");
    let controlColor = resolveColor(shell, "--chapchoo-color-secondary");
    let canvasColor = resolveColor(shell, "--chapchoo-color-canvas");

    function enqueue(): void {
      if (frame || !live) return;
      frame = window.requestAnimationFrame((time) => {
        frame = 0;
        if (shell) update(time, shell);
      });
    }

    function update(time: number, surface: HTMLElement): void {
      if (inFlight) {
        redraw = true;
        return;
      }
      inFlight = true;
      redraw = false;
      const progress = motion.matches
        ? 1
        : Math.min(1, Math.max(0, (time - started) / fadeDuration));
      const mix = progress * progress * (3 - 2 * progress);
      lastOpacity.current = initial + (target - initial) * mix;
      const computed = getComputedStyle(surface);
      const navigationWidth =
        (Number.parseFloat(
          computed.getPropertyValue("--desktop-sidebar-width"),
        ) || 0) +
        (Number.parseFloat(
          computed.getPropertyValue("--desktop-server-rail-width"),
        ) || 0);
      void invoke<ToolbarMetrics>("desktop_toolbar", {
        style: {
          navigationWidth,
          navigationOpacity: lastOpacity.current,
          canvasColor,
          navigationColor,
          controlColor,
        },
      })
        .then((metrics) => {
          if (!live) return;
          surface.style.setProperty(
            "--desktop-header-height",
            metrics.height + "px",
          );
          surface.style.setProperty(
            "--desktop-control-leading",
            metrics.leading + "px",
          );
          surface.style.setProperty(
            "--desktop-control-center",
            metrics.center + "px",
          );
          surface.dataset.nativeToolbar = "true";
        })
        .catch(() => {
          if (live) surface.removeAttribute("data-native-toolbar");
        })
        .finally(() => {
          inFlight = false;
          if (progress < 1 || redraw) enqueue();
        });
    }

    const appearance = new MutationObserver(() => {
      navigationColor = resolveColor(shell, "--chapchoo-color-navigation");
      controlColor = resolveColor(shell, "--chapchoo-color-secondary");
      canvasColor = resolveColor(shell, "--chapchoo-color-canvas");
      enqueue();
    });
    appearance.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-mantine-color-scheme"],
    });
    motion.addEventListener("change", enqueue);
    transparency.addEventListener("change", enqueue);
    window.addEventListener("resize", enqueue);
    enqueue();
    return (): void => {
      live = false;
      window.cancelAnimationFrame(frame);
      appearance.disconnect();
      motion.removeEventListener("change", enqueue);
      transparency.removeEventListener("change", enqueue);
      window.removeEventListener("resize", enqueue);
    };
  }, [sidebarOpen, hasServerRail]);

  return (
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
      <div className={styles.drag} data-tauri-drag-region aria-hidden="true" />
    </div>
  );
}
