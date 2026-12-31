import { CodexLaunchFailure } from "@chapchoo/rpc-client/conversations";
import { conversationHeader } from "./conversation.js";
import { call, readMessagePage } from "./rpc.js";
import type * as Wire from "@chapchoo/rpc-client/conversations";
import type { ConversationApi } from "./conversation.js";
import type { ConversationMessageApi } from "./conversation-messages.js";
import type { ConversationRegion } from "./conversation-types.js";

export function conversationApi(
  client: Wire.ConversationsClient,
  token: string | null,
): ConversationApi {
  return {
    current: (value) => call(client.current.bind(client), value, token),
    records: (value) => call(client.records.bind(client), value, token),
    latestPlan: (value) => call(client.latestPlan.bind(client), value, token),
    inputs: (value) => call(client.inputs.bind(client), value, token),
    readInput: (value) => call(client.readInput.bind(client), value, token),
    fields: (value) => call(client.fields.bind(client), value, token),
    readField: (value) => call(client.readField.bind(client), value, token),
    liveRequests: (value) =>
      call(client.liveRequests.bind(client), value, token),
    requestAnswer: (value) =>
      call(client.requestAnswer.bind(client), value, token),
    readAnswer: (value) => call(client.readAnswer.bind(client), value, token),
    submitInput: (value) =>
      call(
        client.submitInput.bind(client),
        { ...value, content: Buffer.from(value.content) },
        token,
      ),
    submitAttachedInput: (value) =>
      call(
        client.submitAttachedInput.bind(client),
        {
          ...value,
          piece: value.piece && {
            ...value.piece,
            content: Buffer.from(value.piece.content),
          },
        },
        token,
      ),
    inputResult: (value) => call(client.inputResult.bind(client), value, token),
    submitIndependentInput: (value) =>
      call(
        client.submitIndependentInput.bind(client),
        {
          ...value,
          piece: value.piece && {
            ...value.piece,
            content: Buffer.from(value.piece.content),
          },
        },
        token,
      ),
    readInputAttempt: (value) =>
      call(client.readInputAttempt.bind(client), value, token),
    closeInputAttempt: (value) =>
      call(client.closeInputAttempt.bind(client), value, token),
    deleteInput: (value) => call(client.deleteInput.bind(client), value, token),
    retryInput: (value) => call(client.retryInput.bind(client), value, token),
    submitAnswer: (value) =>
      call(
        client.submitAnswer.bind(client),
        { ...value, content: Buffer.from(value.content) },
        token,
      ),
    answerResult: (value) =>
      call(client.answerResult.bind(client), value, token),
    stop: (value) => call(client.stop.bind(client), value, token),
    stopResult: (value) => call(client.stopResult.bind(client), value, token),
  };
}
export async function readConversationInputTarget(
  client: Wire.ConversationsClient,
  token: string,
  agentId: string,
): Promise<ConversationRegion> {
  const { conversation, attachmentUploadAvailable } = await call(
    client.inputTarget.bind(client),
    { agentId },
    token,
  );
  return {
    header: conversationHeader(agentId, {
      conversation,
      attachmentUploadAvailable,
      observedNative: undefined,
      startup: undefined,
      work: undefined,
      waitingForInput: false,
      codexLaunchFailure: CodexLaunchFailure.CODEX_LAUNCH_FAILURE_UNSPECIFIED,
    }),
    records: [],
    renderedAt: Date.now(),
  };
}
export function conversationMessageApi(
  client: Wire.ConversationsClient,
  token: string | null,
): ConversationMessageApi {
  return {
    readMessagePage: (value, receive) =>
      readMessagePage(client, value, token, receive),
  };
}
