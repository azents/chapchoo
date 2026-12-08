import { ConversationBody } from "@chapchoo/chat/components/ConversationBody";
import { chatCopy } from "@chapchoo/chat/copy";
import { AgentTheme } from "@chapchoo/ui/AgentTheme";
import { Box } from "@mantine/core";
import { conversationReviewRecords } from "./recordPresentationFixture";
import type { ConversationControls } from "../types";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import type { ReactElement } from "react";

const controls: ConversationControls = {
  region: {
    header: {
      agentId: "agent",
      conversationId: "conversation",
      state: "ready",
      foreground: "idle",
    },
    records: conversationReviewRecords,
    renderedAt: 1,
  },
  read: "ready",
  readingOlder: false,
  drafts: {},
  stop: "idle",
  onRead: () => {},
  onOlder: () => {},
  onLatest: () => {},
  onHistory: () => {},
  onQuestionOption: () => {},
  onQuestionField: () => {},
  onAnswer: () => {},
};
function Fixture({
  teal,
  locale,
  historical,
}: {
  teal: boolean;
  locale: string;
  historical: boolean;
}): ReactElement {
  return (
    <AgentTheme palette={teal ? "teal" : null}>
      <Box maw="49rem" p="lg" mx="auto">
        <ConversationBody
          controls={{
            ...controls,
            region: {
              ...controls.region,
              records: historical
                ? conversationReviewRecords.map((record) =>
                    record.nativeId === "draft-publication"
                      ? {
                          ...record,
                          title: "mcp.chapchoo.publish_text",
                          toolInput: {
                            json: (record.toolInput?.json ?? "").replace(
                              '"tool":"send_message"',
                              '"tool":"publish_text"',
                            ),
                          },
                        }
                      : record,
                  )
                : conversationReviewRecords,
            },
          }}
          copy={chatCopy(locale)}
          writable={false}
          nativeWritable={false}
          agentName="Fixture Agent"
          surface="history"
        />
      </Box>
    </AgentTheme>
  );
}
const meta = {
  title: "Chat/Record presentation",
  component: Fixture,
  args: { teal: false, locale: "ko-KR", historical: false },
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Fixture>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Default: Story = {};
export const ScopedTeal: Story = { args: { teal: true } };
export const English: Story = { args: { locale: "en-US" } };
export const Japanese: Story = { args: { locale: "ja-JP" } };
export const French: Story = { args: { locale: "fr-FR" } };
export const HistoricalPublication: Story = { args: { historical: true } };
