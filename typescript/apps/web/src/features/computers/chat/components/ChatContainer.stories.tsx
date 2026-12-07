import { DisplayProvider } from "@/shared/preferences/DisplayProvider";
import { RpcProvider } from "@/shared/rpc/provider";
import { useChatContainer } from "../containers/useChatContainer";
import { Chat } from "./Chat";
import {
  attachmentContainerInput,
  attachmentPresentation,
  containerFailure,
  containerInput,
  containerUser,
  deferredContainerInput,
  firstAttachmentContainerInput,
  unavailableAttachmentContainerInput,
} from "./chatContainerFixture";
import type { DeferredComputerState } from "./chatContainerFixture";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import type { ReactElement } from "react";

function Container({
  queued,
  state,
  attachments,
}: {
  queued: boolean;
  state?: DeferredComputerState;
  attachments: boolean | "first" | "unavailable" | "presentation";
}): ReactElement {
  const props = useChatContainer(
    queued
      ? containerFailure
      : attachments === "presentation"
        ? attachmentPresentation(state === "stopped")
        : state
          ? deferredContainerInput(state)
          : attachments === "first"
            ? firstAttachmentContainerInput
            : attachments === "unavailable"
              ? unavailableAttachmentContainerInput
              : attachments
                ? attachmentContainerInput
                : containerInput,
  );
  return <Chat {...props} />;
}
/** Transport fixture: executable component tests intercept every API request. */
function Fixture({
  queued = false,
  state,
  attachments = false,
}: {
  queued?: boolean;
  state?: DeferredComputerState;
  attachments?: boolean | "first" | "unavailable" | "presentation";
}): ReactElement {
  const value = { language: "en", region: "en-US", timeZone: "UTC" };
  const identity = { type: "LOADED" as const, data: containerUser };
  return (
    <RpcProvider initialIdentity={identity}>
      <DisplayProvider
        basePath=""
        initial={{
          identity,
          value,
          defaults: value,
          explicit: {},
          instant: 1,
          zones: ["UTC"],
        }}
      >
        <Container queued={queued} state={state} attachments={attachments} />
      </DisplayProvider>
    </RpcProvider>
  );
}
const meta = {
  title: "Chat/Container transport",
  component: Fixture,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Fixture>;
export default meta;
type Story = StoryObj<typeof meta>;
export const EnqueueFailure: Story = {};
export const RemovalRace: Story = { args: { queued: true } };
export const Stopped: Story = { args: { state: "stopped" } };
export const Starting: Story = { args: { state: "starting" } };
export const Restoring: Story = { args: { state: "restoring" } };
export const Attachments: Story = { args: { attachments: true } };
export const FirstAttachments: Story = { args: { attachments: "first" } };
export const AttachmentPresentation: Story = {
  args: { attachments: "presentation" },
};
export const StoppedAttachmentPresentation: Story = {
  args: { attachments: "presentation", state: "stopped" },
};
export const UnavailableAttachments: Story = {
  args: { attachments: "unavailable" },
};
