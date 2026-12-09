import * as Wire from "@chapchoo/rpc-client/wire/conversations";
import {
  answerDelivery,
  conversationHeader,
  readConversationActivity,
  readConversationRegion,
  stopObservation,
  submitConversationAnswer,
  submitConversationInput,
} from "@chapchoo/web-core/conversation";
import { readConversationMessages } from "@chapchoo/web-core/conversation-messages";
import {
  decodeSavedSupply,
  encodeHarnessSupply,
} from "@chapchoo/web-core/conversation-supply";
import { instructionEvidence } from "@chapchoo/web-core/instruction-evidence";
import { chatRequestError } from "./chatRequestError";
import { callClient, invokeClient } from "./clientProtocol";
import { desktopChat } from "./desktopChat";
import type { ClientScope } from "./clientProtocol";
import type {
  ChatOperations,
  RemoteSupplyOperations,
  ModelChoice,
  ModelReceipt,
  ModelTuning,
} from "./desktopChat";
import type { InputReceipt } from "@chapchoo/web-core/conversation-types";
import type { ConversationApi } from "@chapchoo/web-core/conversation";
import type { ConversationMessageApi } from "@chapchoo/web-core/conversation-messages";

const speeds = {
  standard: Wire.ModelSpeed.MODEL_SPEED_STANDARD,
  fast: Wire.ModelSpeed.MODEL_SPEED_FAST,
  ultrafast: Wire.ModelSpeed.MODEL_SPEED_ULTRAFAST,
};
const permissions = {
  approve_for_me: Wire.PermissionMode.PERMISSION_MODE_APPROVE_FOR_ME,
  full_access: Wire.PermissionMode.PERMISSION_MODE_FULL_ACCESS,
  ask_for_approval: Wire.PermissionMode.PERMISSION_MODE_ASK_FOR_APPROVAL,
};

function readOption<Key extends string>(
  options: Record<Key, number>,
  value: number | undefined,
): Key | undefined {
  for (const key in options) {
    if (options[key] === value) return key;
  }
  return undefined;
}

function tuning(value: Wire.ModelTuning | undefined): ModelTuning {
  return {
    effort: value?.effort,
    speed: readOption(speeds, value?.speed),
    permission_mode: readOption(permissions, value?.permissionMode),
  };
}

function model(value: Wire.ModelChoice | undefined): ModelChoice | null {
  if (!value) return null;
  const { id, label, capabilities } = value;
  return {
    id,
    label,
    capabilities: capabilities && {
      efforts: capabilities.efforts,
      speeds: capabilities.speeds.flatMap((value) => {
        const speed = readOption(speeds, value);
        return speed ? [speed] : [];
      }),
    },
  };
}

function modelReceipt(value: Wire.ModelSaveReceipt): ModelReceipt {
  return {
    requestId: value.requestId,
    model: model(value.model),
    tuning: tuning(value.tuning),
  };
}

function bindClient(scope: ClientScope) {
  return function bind<Input, Result>(
    operation: string,
    request: { encode: (value: Input) => { finish: () => Uint8Array } },
    reply: { decode: (value: Uint8Array) => Result },
  ): (input: Input) => Promise<Result> {
    return (input) => callClient(scope, operation, request, reply, input);
  };
}

function receipt({
  id,
  conversationId,
  requestId,
}: Wire.InputAcceptance): InputReceipt {
  return { id, conversationId, requestId };
}

async function readMessagePage(
  scope: ClientScope,
  request: Wire.OwnerMessagesRequest,
  receive: (frame: Wire.MessagePageFrame) => void,
): Promise<boolean> {
  const payload = Array.from(
    Wire.OwnerMessagesRequest.encode(request).finish(),
  );
  const response = await invokeClient<ArrayBuffer>(
    scope,
    "desktop_client_message_page",
    { payload },
  );
  const bytes = new Uint8Array(response);
  const lengths = new DataView(response);
  let cursor = 0;
  while (cursor < bytes.length) {
    if (cursor + 4 > bytes.length)
      throw new Error("Conversation message page is incomplete");
    const length = lengths.getUint32(cursor, true);
    cursor += 4;
    const end = cursor + length;
    if (!length || end > bytes.length)
      throw new Error("Conversation message frame is incomplete");
    receive(Wire.MessagePageFrame.decode(bytes.subarray(cursor, end)));
    cursor = end;
  }
  return bytes.length > 0;
}

export function remoteChat(scope: ClientScope): ChatOperations {
  const agentId = scope.agentId;
  if (!agentId) throw new Error("An Agent must be selected.");
  const rpc = bindClient(scope);
  const api: ConversationApi & ConversationMessageApi = {
    current: rpc(
      "current",
      Wire.OwnerConversationRequest,
      Wire.OwnerConversation,
    ),
    records: rpc("records", Wire.OwnerRecordsRequest, Wire.RecordRegion),
    latestPlan: rpc("latest_plan", Wire.RecordSource, Wire.RecordRegion),
    inputs: rpc("inputs", Wire.OwnerInputsRequest, Wire.RetainedInputs),
    readInput: rpc("read_input", Wire.OwnerInputRead, Wire.FieldChunk),
    deleteInput: (input) =>
      callClient(
        scope,
        "delete_input",
        Wire.OwnerDeleteInput,
        { decode: () => undefined },
        input,
      ),
    retryInput: rpc("retry_input", Wire.OwnerRetryInput, Wire.InputAcceptance),
    fields: rpc("fields", Wire.OwnerFieldsRequest, Wire.RecordFields),
    readField: rpc("read_field", Wire.OwnerFieldRead, Wire.FieldChunk),
    liveRequests: rpc(
      "live_requests",
      Wire.OwnerLiveRequests,
      Wire.LiveRequestList,
    ),
    requestAnswer: rpc(
      "request_answer",
      Wire.OwnerRequestAnswer,
      Wire.OwnerAnswerStatus,
    ),
    readAnswer: rpc("read_answer", Wire.OwnerAnswerRead, Wire.FieldChunk),
    submitInput: rpc(
      "submit_input",
      Wire.OwnerInputPiece,
      Wire.OwnerInputProgress,
    ),
    submitAttachedInput: rpc(
      "submit_attached_input",
      Wire.OwnerAttachedInputPiece,
      Wire.OwnerInputProgress,
    ),
    inputResult: rpc(
      "input_result",
      Wire.OwnerInputResultRequest,
      Wire.OwnerInputStatus,
    ),
    messages: rpc("messages", Wire.OwnerMessagesRequest, Wire.MessageRegion),
    readMessage: rpc("read_message", Wire.OwnerMessageRead, Wire.FieldChunk),
    readMessagePage: (request, receive) =>
      readMessagePage(scope, request, receive),
    submitAnswer: rpc(
      "submit_answer",
      Wire.OwnerAnswerPiece,
      Wire.OwnerAnswerProgress,
    ),
    answerResult: rpc(
      "answer_result",
      Wire.OwnerAnswerResultRequest,
      Wire.OwnerAnswerStatus,
    ),
    stop: rpc("stop", Wire.OwnerStopRequest, Wire.StopReceipt),
    stopResult: rpc(
      "stop_result",
      Wire.OwnerStopResultRequest,
      Wire.OptionalStopReceipt,
    ),
  };
  return {
    current: async (agentId) =>
      conversationHeader(agentId, await api.current({ agentId })),
    openExternal: desktopChat.openExternal,
    messages: (input) => readConversationMessages(api, input),
    activity: (input) => readConversationActivity(api, input),
    history: (input) => readConversationRegion(api, input),
    send: async ({
      snapshot,
      ...draft
    }): ReturnType<ChatOperations["send"]> => {
      try {
        return {
          type: "accepted",
          receipt: await submitConversationInput(api, {
            ...draft,
            snapshotId: snapshot,
          }),
        };
      } catch (failure) {
        if (
          typeof failure === "string" &&
          chatRequestError(failure) === "rejected"
        ) {
          return { type: "rejected", error: failure };
        }
        throw failure;
      }
    },
    retry: async ({ agentId, conversationId, snapshot, ...retry }) =>
      receipt(
        await api.retryInput({
          ...retry,
          scope: {
            agentId,
            conversationId,
            target: snapshot ? { snapshotId: snapshot } : { notStarted: {} },
          },
        }),
      ),
    delete: async (
      { agentId, conversationId, snapshotId },
      requestId,
    ): ReturnType<ChatOperations["delete"]> => {
      await api.deleteInput({
        requestId,
        scope: {
          agentId,
          conversationId,
          target: snapshotId ? { snapshotId } : { notStarted: {} },
        },
      });
    },
    acceptance: async ({
      agentId,
      conversationId,
      requestId,
    }): ReturnType<ChatOperations["acceptance"]> => {
      const id =
        conversationId ??
        (await api.current({ agentId })).conversation?.conversationId;
      if (!id) return null;
      const { acceptance } = await api.inputResult({
        agentId,
        conversationId: id,
        requestId,
      });
      return acceptance ? receipt(acceptance) : null;
    },
    answer: async ({ scope, target, requestId, responderToken, answer }) => ({
      ...(await submitConversationAnswer(api, {
        source: { ...scope, snapshotId: target.snapshotId },
        target,
        requestId,
        responderToken,
        answer,
      })),
      requestId,
      responderToken,
      conversationId: scope.conversationId,
    }),
    answerResult: async (
      { agentId, conversationId },
      requestId,
    ): ReturnType<ChatOperations["answerResult"]> => {
      const { acceptance } = await api.answerResult({
        agentId,
        conversationId,
        requestId,
      });
      if (!acceptance) return null;
      return {
        id: acceptance.id,
        conversationId: acceptance.conversationId,
        requestId: acceptance.requestId,
        responderToken: acceptance.responderToken,
        delivery: answerDelivery(acceptance.delivery),
      };
    },
    stop: async ({
      scope,
      target,
      workId,
      requestId,
    }): ReturnType<ChatOperations["stop"]> => {
      const result = await api.stop({
        ...scope,
        requestId,
        target: { source: target, workId },
      });
      if (!result.target?.source) throw new Error("Missing Stop target");
      return {
        conversationId: result.conversationId,
        target: result.target.source,
        workId: result.target.workId,
        requestId: result.requestId,
        observation: stopObservation(result),
      };
    },
    model: async (agentId): ReturnType<ChatOperations["model"]> => {
      const value = await rpc(
        "model",
        Wire.OwnerConversationRequest,
        Wire.OwnerConversationModel,
      )({ agentId });
      if (!value.target?.native) return null;
      return {
        target: { ...value.target, native: value.target.native },
        model: model(value.current),
        savedRequestId: value.savedRequestId ?? null,
        options:
          value.options?.choices.flatMap((choice) => model(choice) ?? []) ??
          null,
        recoveryOperationId: value.recovery?.operationId ?? null,
        tuning: tuning(value.savedTuning),
        permissionModes:
          value.options?.permissionModes.flatMap(
            (value) => readOption(permissions, value) ?? [],
          ) ?? [],
      };
    },
    modelSave: async ({ tuning, ...draft }) =>
      modelReceipt(
        await rpc(
          "save_model",
          Wire.OwnerModelSave,
          Wire.ModelSaveReceipt,
        )({
          ...draft,
          tuning: {
            effort: tuning.effort,
            speed: tuning.speed && speeds[tuning.speed],
            permissionMode:
              tuning.permission_mode && permissions[tuning.permission_mode],
          },
        }),
      ),
    modelResult: async (
      agentId,
      requestId,
    ): ReturnType<ChatOperations["modelResult"]> => {
      const { receipt } = await rpc(
        "model_result",
        Wire.OwnerModelSaveResult,
        Wire.OptionalModelSaveReceipt,
      )({ agentId, requestId });
      return receipt ? modelReceipt(receipt) : null;
    },
    supply: {
      read: async () =>
        decodeSavedSupply(
          await rpc(
            "get_supply",
            Wire.OwnerConversationRequest,
            Wire.SavedSupply,
          )({ agentId }),
        ),
      save: async ({ choice, ...request }) =>
        decodeSavedSupply(
          await rpc(
            "save_supply",
            Wire.SaveSupplyRequest,
            Wire.SavedSupply,
          )({
            agentId,
            ...request,
            supply: encodeHarnessSupply(choice),
          }),
        ),
      result: async (
        requestId,
      ): ReturnType<RemoteSupplyOperations["result"]> => {
        const { receipt } = await rpc(
          "supply_result",
          Wire.SupplySaveResultRequest,
          Wire.OptionalSavedSupply,
        )({ agentId, requestId });
        return receipt ? decodeSavedSupply(receipt) : null;
      },
    },
    systemPrompt: async (
      agentId,
      conversationId,
    ): ReturnType<ChatOperations["systemPrompt"]> => {
      const { prompt } = await rpc(
        "system_prompt",
        Wire.OwnerConversationRequest,
        Wire.CurrentSystemPrompt,
      )({ agentId });
      if (!prompt) return null;
      if (prompt.conversationId !== conversationId)
        throw new Error("Instruction evidence owner changed");
      return instructionEvidence(prompt, { agentId });
    },
  };
}
