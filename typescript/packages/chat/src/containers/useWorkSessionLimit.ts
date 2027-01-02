"use client";

import { useEffect, useState } from "react";
import type { WorkSessionLimitStatus } from "@chapchoo/rpc-client/wire/computers";
import type { WorkSessionClient } from "../agentTaskClient";
import { workSessionCopy } from "../workSessionCopy";

export function useWorkSessionLimit({
  agentId,
  client,
  locale,
}: {
  agentId: string;
  client: WorkSessionClient;
  locale: string;
}) {
  const [setting, setSetting] = useState<WorkSessionLimitStatus>();
  const [value, setValue] = useState<number | string>("");
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const [loadFailed, setLoadFailed] = useState(false);
  const [revision, setRevision] = useState(0);
  const copy = workSessionCopy(locale);

  useEffect(() => {
    let active = true;
    setLoadFailed(false);
    void client
      .getLimit({ agentId })
      .then((current) => {
        if (!active) return;
        setSetting(current.limit > 0 ? current : undefined);
        setValue(current.limit);
      })
      .catch(() => {
        if (active) setLoadFailed(true);
      });
    return () => {
      active = false;
    };
  }, [agentId, client, revision]);

  async function save(limit?: number) {
    setFailed(false);
    setSaving(true);
    try {
      const current = await client.setLimit({ agentId, limit });
      setSetting(current);
      setValue(current.limit);
    } catch {
      setFailed(true);
    } finally {
      setSaving(false);
    }
  }
  const valid =
    typeof value === "number" &&
    Number.isInteger(value) &&
    value > 0 &&
    value <= 0xffffffff;

  return {
    setting,
    value,
    setValue,
    saving,
    failed,
    valid,
    copy,
    save,
    loadFailed,
    reload: () => setRevision((version) => version + 1),
  };
}
