import { AppFrame } from "@chapchoo/ui/AppFrame";
import { ApplicationShellContent } from "@chapchoo/ui/ApplicationShell";
import { AppNavigationContext } from "@chapchoo/ui/AppNavigation";
import { computerCopy } from "@chapchoo/web-core/computer-messages";
import { Button, Drawer, Stack } from "@mantine/core";
import { useState } from "react";
import { AgentNavigation } from "./AgentNavigation";
import type { AgentNavigationProps } from "./AgentNavigation";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import type { ReactElement } from "react";

function Fixture({
  showUnread = false,
}: {
  showUnread?: boolean;
}): ReactElement {
  const [mobile, setMobile] = useState(false);
  const props: AgentNavigationProps = {
    basePath: "",
    copy: computerCopy("en-US"),
    titleHref: "/teams/design/agents",
    createHref: "/teams/design/new-agent",
    createLabel: "Create Agent",
    allAgentsLabel: "All Agents",
    notificationStates: showUnread
      ? [
          { agentId: "corgi", unreadCount: 0n, muted: false },
          { agentId: "agent-1", unreadCount: 3n, muted: false },
          { agentId: "agent-2", unreadCount: 12n, muted: false },
          { agentId: "agent-3", unreadCount: 7n, muted: true },
        ]
      : [],
    selectedHandle: "corgi",
    agentHref: (handle) => `/teams/design/agents/${handle}/chat`,
    items: [
      {
        id: "corgi",
        authentication: null,
        teamId: "design",
        name: "Corgi",
        handle: "corgi",
        paletteKey: "sage",
        profileImage: {
          id: "image",
          assetKey: "03-corgi",
        },
        computer: {
          kind: "cloud",
          operation: "start",
          requestId: "request",
          power: "running",
          lastKnownPower: "running",
          phase: "completed",
          intent: "running",
          management: "connected",
          connector: "connected",
          saved: "verified",
          observedAt: null,
          actions: [],
          forceRemoveAvailable: false,
          startDelayed: false,
          preparationRetryAvailable: false,
        },
      },
    ],
    status: "ready",
  };
  const sample = props.items[0];
  if (!sample) {
    throw new Error("Navigation fixture requires an Agent");
  }
  props.items = Array.from({ length: 6 }, (_, index) =>
    index === 0
      ? sample
      : {
          ...sample,
          id: `agent-${index}`,
          name: `Agent ${index}`,
          handle: `agent-${index}`,
        },
  );
  const content = <AgentNavigation {...props} />;
  return (
    <AppNavigationContext.Provider
      value={{
        label: "Design team",
        items: [{ key: "team", label: "Team settings", href: "/teams/design" }],
        content,
        header: "Design team",
        trigger: null,
        homeHref: "/",
      }}
    >
      <AppFrame>
        <ApplicationShellContent
          mascotReplayLabel="Replay character animation"
          basePath=""
          title="Agent settings"
          contextLabel="Design team"
          navigation={[]}
        >
          <Stack>
            <Button onClick={() => setMobile(true)}>Open navigation</Button>
          </Stack>
        </ApplicationShellContent>
      </AppFrame>
      <Drawer
        opened={mobile}
        onClose={() => setMobile(false)}
        title="Design team"
      >
        <AgentNavigation {...props} />
      </Drawer>
    </AppNavigationContext.Provider>
  );
}

const meta = {
  title: "Navigation/Team Agents",
  component: Fixture,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Fixture>;
export default meta;
type Story = StoryObj<typeof meta>;
export const TeamPage: Story = {};

export const UnreadCounts: Story = { args: { showUnread: true } };
