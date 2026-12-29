import type { ChatInput } from "../types";
import type { User } from "@chapchoo/web-core/browser";

export const containerUser = {
  id: "fixture-user",
  email: "owner@example.invalid",
  isAdmin: false,
  createdAt: { seconds: 0n, nanos: 0 },
  display: { language: "en", region: "en-US", timeZone: "UTC" },
} satisfies User;
export const containerInput: ChatInput = {
  basePath: "",
  initial: {
    type: "detail",
    renderedAt: 1,
    identity: containerUser.email,
    teamId: "team",
    teamHandle: "my",
    authenticationSnapshots: [],
    agent: {
      id: "agent",
      teamId: "team",
      name: "Corgi",
      handle: "corgi",
      profileImage: { id: "corgi", assetKey: "03-corgi" },
      paletteKey: "teal",
      authentication: null,
      computer: {
        kind: "cloud",
        operation: "start",
        intent: "running",
        requestId: "request",
        power: "running",
        lastKnownPower: "running",
        phase: "completed",
        management: "connected",
        connector: "connected",
        saved: "verified",
        observedAt: 1,
        actions: [],
        forceRemoveAvailable: false,
        startDelayed: false,
        preparationRetryAvailable: false,
      },
    },
  },
  initialConversation: {
    header: {
      agentId: "agent",
      conversationId: "conversation",
      state: "ready",
      foreground: "idle",
      source: {
        agentId: "agent",
        conversationId: "conversation",
        snapshotId: "snapshot",
      },
    },
    records: [],
    inputs: [],
    renderedAt: 1,
  },
  initialMessages: {
    agentId: "agent",
    conversationId: "conversation",
    messages: [],
    through: 0n,
    window: { type: "latest" },
    renderedAt: 1,
  },
};
export const unavailableAttachmentContainerInput: ChatInput = {
  ...containerInput,
  initialConversation: {
    ...containerInput.initialConversation,
    header: {
      ...containerInput.initialConversation.header,
      attachmentUploadAvailable: false,
    },
  },
};
const presentationFiles = [
  { id: "photo", displayName: "Lake.png", hasSavedPreview: true },
  { id: "report", displayName: "Report.pdf", hasSavedPreview: false },
  { id: "video", displayName: "Video.webm", hasSavedPreview: false },
  { id: "lost", displayName: "Missing.png", hasSavedPreview: true },
];
export const attachmentPresentationInput: ChatInput = {
  ...containerInput,
  initialConversation: {
    ...containerInput.initialConversation,
    header: {
      ...containerInput.initialConversation.header,
      attachmentUploadAvailable: true,
    },
    inputs: [
      {
        id: "pending",
        requestId: "pending-request",
        conversationId: "conversation",
        acceptedAt: 3n,
        observation: "accepted",
        text: "Review this while it is waiting.",
        attachments: [
          {
            id: "pending-photo",
            displayName: "Waiting.png",
            hasSavedPreview: true,
          },
        ],
      },
    ],
  },
  initialMessages: {
    ...containerInput.initialMessages,
    through: 2n,
    messages: [
      {
        id: "sent",
        role: "user",
        text: "Use these files for the cover.",
        order: 1n,
        receivedAt: 1n,
        attachments: presentationFiles,
      },
      {
        id: "received",
        role: "agent",
        text: "Here's the revised cover.",
        order: 2n,
        receivedAt: 2n,
        attachments: [
          {
            id: "received-photo",
            displayName: "Cover.png",
            hasSavedPreview: true,
          },
        ],
      },
    ],
  },
};
export function attachmentPresentation(stopped: boolean): ChatInput {
  const input = attachmentPresentationInput;
  if (!stopped || input.initial.type !== "detail") {
    return input;
  }
  return {
    ...input,
    initial: {
      ...input.initial,
      agent: {
        ...input.initial.agent,
        computer: {
          ...input.initial.agent.computer,
          operation: "stop",
          intent: "stopped",
          power: "stopped",
          lastKnownPower: "stopped",
          connector: "disconnected",
          actions: [{ action: "start", available: true, reason: null }],
        },
      },
    },
  };
}
export const attachmentContainerInput: ChatInput = {
  ...containerInput,
  initialConversation: {
    ...containerInput.initialConversation,
    header: {
      ...containerInput.initialConversation.header,
      native: { snapshotId: "snapshot", nativeSessionId: "fixture-thread" },
      attachmentUploadAvailable: true,
    },
    inputs: [
      {
        id: "retained-input",
        requestId: "retained-request",
        conversationId: "conversation",
        acceptedAt: 2n,
        observation: "accepted",
        attachments: [
          {
            id: "retained-file",
            displayName: "waiting.gif",
            hasSavedPreview: true,
          },
        ],
      },
    ],
  },
  initialMessages: {
    ...containerInput.initialMessages,
    through: 1n,
    messages: [
      {
        id: "shared-message",
        role: "agent",
        order: 1n,
        receivedAt: 1n,
        text: "Fixture file return",
        attachments: [
          {
            id: "shared-file",
            displayName: "report.bin",
            hasSavedPreview: false,
          },
        ],
      },
    ],
  },
};
export const firstAttachmentContainerInput: ChatInput = {
  ...attachmentContainerInput,
  initial: deferredContainerInput("stopped").initial,
  initialConversation: {
    ...attachmentContainerInput.initialConversation,
    header: {
      agentId: "agent",
      state: "notStarted",
      foreground: "idle",
      attachmentUploadAvailable: true,
    },
    inputs: [],
  },
  initialMessages: {
    ...containerInput.initialMessages,
    conversationId: void 0,
  },
};
export const containerFailure: ChatInput = {
  ...containerInput,
  initialConversation: {
    ...containerInput.initialConversation,
    inputs: [
      {
        id: "failed-input",
        requestId: "failed-request",
        conversationId: "conversation",
        acceptedAt: 1n,
        text: "Retained failed queue item",
        observation: "failed",
      },
    ],
    latestInput: { requestId: "failed-request", observation: "failed" },
  },
};

export type DeferredComputerState = "stopped" | "starting" | "restoring";
export function deferredContainerInput(
  state: DeferredComputerState,
): ChatInput {
  if (containerInput.initial.type !== "detail") {
    throw new Error("Deferred fixture requires Agent detail");
  }
  const stopped = state === "stopped";
  return {
    ...containerInput,
    initial: {
      ...containerInput.initial,
      agent: {
        ...containerInput.initial.agent,
        computer: {
          ...containerInput.initial.agent.computer,
          operation: stopped ? "stop" : "start",
          intent: stopped ? "stopped" : "running",
          power: stopped ? "stopped" : "unknown",
          lastKnownPower: "stopped",
          phase: stopped ? "completed" : "starting",
          connector: "disconnected",
          actions: stopped
            ? [{ action: "start", available: true, reason: null }]
            : [],
        },
      },
    },
    initialConversation: {
      ...containerInput.initialConversation,
      header: {
        ...containerInput.initialConversation.header,
        state: state === "restoring" ? "loading" : "ready",
      },
    },
  };
}
