"use client";

import { GitHubTools } from "@chapchoo/chat/components/GitHubTools";
import { githubClient } from "@chapchoo/web-core/github-tools";
import { Stack } from "@mantine/core";
import { useMemo } from "react";
import { trpc } from "@/shared/rpc/client";
import { McpServersPage } from "./McpServersPage";

export function AgentToolsPage({
  agentId,
  teamId,
}: {
  agentId: string;
  teamId: string;
}) {
  const { client: rpc } = trpc.useUtils();
  const github = useMemo(
    () =>
      githubClient(async (operation, payload) =>
        Uint8Array.from(
          await rpc.computers.github.command.mutate({
            operation,
            payload: Array.from(payload),
          }),
        ),
      ),
    [rpc],
  );
  return (
    <Stack gap="xl">
      <GitHubTools agentId={agentId} teamId={teamId} client={github} />
      <McpServersPage agentId={agentId} />
    </Stack>
  );
}
