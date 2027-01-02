"use client";

import { useEffect, useState } from "react";
import type {
  WorkSessionList as WorkSessionResult,
  WorkSessionRow,
} from "@chapchoo/rpc-client/wire/computers";
import type { WorkSessionClient } from "../agentTaskClient";
import { affects, useChanges } from "../changes";
import { workSessionCopy } from "../workSessionCopy";

type Props = {
  agentId: string;
  taskId: string;
  locale: string;
  client: WorkSessionClient;
  basePath?: string;
  openSession: (session: WorkSessionRow) => void;
};

export function useWorkSessionList({
  agentId,
  taskId,
  locale,
  client,
  openSession,
  basePath = "",
}: Props) {
  const [result, setResult] = useState<WorkSessionResult>();
  const [revision, setRevision] = useState(0);
  const [failed, setFailed] = useState(false);
  const reload = () => setRevision((value) => value + 1);
  const changes = useChanges();
  const copy = workSessionCopy(locale);
  useEffect(() => {
    return changes?.observe((change) => {
      if (affects(change, agentId)) setRevision((value) => value + 1);
    });
  }, [agentId, changes]);
  useEffect(() => {
    let current = true;
    void client
      .list({ agentId, taskId })
      .then((result) => {
        if (!current) return;
        setResult(result);
        setFailed(false);
      })
      .catch(() => {
        if (current) setFailed(true);
      });
    return () => {
      current = false;
    };
  }, [agentId, client, revision, taskId]);
  return { result, copy, locale, openSession, basePath, failed, reload };
}
