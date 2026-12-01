"use client";
import { useLayoutEffect, useRef, useState } from "react";
import type { RefObject } from "react";

/** The content keeps its natural size while the surrounding chip transitions. */
export function useActivityIndicatorSize(): {
  content: RefObject<HTMLDivElement | null>;
  size?: { width: number; height: number };
} {
  const content = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ width: number; height: number }>();

  useLayoutEffect(() => {
    const node = content.current;
    if (!node) {
      return;
    }
    function measure(element: HTMLDivElement): void {
      const { width, height } = element.getBoundingClientRect();
      setSize((previous) =>
        previous?.width === width && previous.height === height
          ? previous
          : { width, height },
      );
    }
    const observer = new ResizeObserver(() => measure(node));
    observer.observe(node, { box: "border-box" });
    measure(node);
    return () => observer.disconnect();
  }, []);
  return { content, size };
}
