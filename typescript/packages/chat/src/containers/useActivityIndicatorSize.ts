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
    const observer = new ResizeObserver(([entry]) => {
      // Use layout size so the enclosing chip's pulse cannot inflate it.
      const box = entry?.borderBoxSize[0];
      if (!box) {
        return;
      }
      const { inlineSize: width, blockSize: height } = box;
      setSize((previous) =>
        previous?.width === width && previous.height === height
          ? previous
          : { width, height },
      );
    });
    observer.observe(node, { box: "border-box" });
    return () => observer.disconnect();
  }, []);
  return { content, size };
}
