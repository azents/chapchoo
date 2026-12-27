import { ChatFiles } from "@chapchoo/chat/components/ChatFiles";
import { useSearchParams } from "@storybook/nextjs-vite/navigation.mock";
import { ReadonlyURLSearchParams } from "next/navigation";
import { useMemo, useState, useSyncExternalStore } from "react";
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
import type { NativeAttachmentAccess } from "@chapchoo/chat/components/ChatFiles";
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
function watchStoryNavigation(listener: () => void): () => void {
  window.addEventListener("popstate", listener);
  return () => window.removeEventListener("popstate", listener);
}

function useStorySearchParams(): ReadonlyURLSearchParams {
  const search = useSyncExternalStore(
    watchStoryNavigation,
    () => window.location.search,
  );
  return new ReadonlyURLSearchParams(search);
}

export const TaskReport: Story = {
  args: { attachments: true },
  beforeEach: () => {
    useSearchParams.mockImplementation(useStorySearchParams);
  },
};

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

function NativeAttachmentFixture(): ReactElement {
  const [saved, setSaved] = useState(false);
  const native = useMemo<NativeAttachmentAccess>(() => {
    let attempts = 0;
    return {
      preview: () => Promise.resolve(new Blob()),
      probe: () => Promise.resolve({ result: "ready", bytes: 13 }),
      open: () => Promise.resolve(new Blob()),
      save: () => {
        attempts += 1;
        if (attempts === 1) {
          // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- Tauri supplies a serialized error code.
          return Promise.reject("not_found");
        }
        setSaved(true);
        return Promise.resolve();
      },
    };
  }, []);
  return (
    <>
      <ChatFiles
        access={{
          locale: "en",
          conversationId: "conversation",
          power: "running",
          native,
        }}
        owner={{ messageId: "message" }}
        files={[
          {
            id: "attachment",
            displayName: "Fixture.txt",
            hasSavedPreview: false,
          },
        ]}
      />
      {saved ? <output>Saved fixture</output> : null}
    </>
  );
}

export const NativeAttachmentActionRecovery: Story = {
  render: () => <NativeAttachmentFixture />,
};
