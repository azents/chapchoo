"use client";

import { useEffect, useRef, useState } from "react";
import type {
  WorkSessionOwnerScope,
  WorkSessionTimelineItem,
} from "@chapchoo/rpc-client/wire/computers";
import type { WorkSessionClient } from "../agentTaskClient";

type Fields = WorkSessionTimelineItem["fields"];
type Expansion = {
  source: Fields;
  status: "reading" | "failed" | "complete";
  fields?: Fields;
};

export function useWorkSessionFields({
  items,
  client,
  scope,
}: {
  items: WorkSessionTimelineItem[] | undefined;
  client: WorkSessionClient;
  scope: WorkSessionOwnerScope;
}) {
  const [expansions, setExpansions] = useState(new Map<bigint, Expansion>());
  const active = useRef(false);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);

  async function expandItem(item: WorkSessionTimelineItem) {
    const started: Expansion = { source: item.fields, status: "reading" };
    setExpansions((previous) => new Map(previous).set(item.ordinal, started));
    function finish(next: Expansion) {
      if (!active.current) return;
      setExpansions((previous) =>
        previous.get(item.ordinal) === started
          ? new Map(previous).set(item.ordinal, next)
          : previous,
      );
    }
    try {
      const fields = await Promise.all(
        item.fields.map(async (field) => {
          if (BigInt(field.body.length) >= field.totalBytes) return field;
          const parts = [field.body];
          let offset = field.body.length;
          while (BigInt(offset) < field.totalBytes) {
            if (!active.current) throw new Error("Work session closed");
            const part = await client.field({
              scope,
              ordinal: item.ordinal,
              field: field.name,
              offset,
            });
            const end = offset + part.body.length;
            if (
              !part.body.length ||
              part.totalBytes !== field.totalBytes ||
              BigInt(end) > field.totalBytes
            ) {
              throw new Error("Work session field changed");
            }
            parts.push(part.body);
            offset = end;
          }
          const body = new Uint8Array(offset);
          let written = 0;
          for (const part of parts) {
            body.set(part, written);
            written += part.length;
          }
          return { ...field, body };
        }),
      );
      finish({ source: item.fields, status: "complete", fields });
    } catch {
      finish({ source: item.fields, status: "failed" });
    }
  }

  const displayItems = items?.map((item) => {
    const cached = expansions.get(item.ordinal);
    // Every fetched row carries a new snapshot. An equal-sized replacement can
    // change data beyond the preview without changing the visible bytes.
    const expansion = cached?.source === item.fields ? cached : undefined;
    return {
      item,
      expanded: expansion?.fields,
      canExpand:
        expansion?.status !== "complete" &&
        item.fields.some(
          (field) => BigInt(field.body.length) < field.totalBytes,
        ),
      reading: expansion?.status === "reading",
      failed: expansion?.status === "failed",
    };
  });
  return { displayItems, expandItem };
}
