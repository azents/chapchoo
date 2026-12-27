import { AgentTasks as SharedAgentTasks } from "@chapchoo/chat/AgentTasks";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { Anchor, Box, Stack } from "@mantine/core";
import Link from "next/link";
import type { useAgentTasksContainer } from "../containers/useAgentTasksContainer";
import type { ReactElement } from "react";

export function AgentTasks({
  authorized,
  initial,
  profile,
  ...tasks
}: ReturnType<typeof useAgentTasksContainer>): ReactElement | null {
  if (!authorized) {
    return null;
  }
  return (
    <AgentTheme palette={initial.agent.paletteKey}>
      <Box component="main" mx="auto" maw="48rem" p="lg">
        <Stack gap="lg">
          <Anchor
            component={Link}
            href={profile}
            style={{ alignSelf: "start" }}
          >
            {initial.agent.name}
          </Anchor>
          <SharedAgentTasks
            agentId={initial.agent.id}
            initial={initial}
            {...tasks}
          />
        </Stack>
      </Box>
    </AgentTheme>
  );
}
