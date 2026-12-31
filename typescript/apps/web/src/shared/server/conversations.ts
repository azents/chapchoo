import "server-only";
import { attempt } from "@chapchoo/web-core/boundary";
import {
  answerDelivery,
  independentInputKey,
  independentInputTarget,
  readConversationActivity,
  readConversationRegion,
  stopObservation,
  submitConversationAnswer,
  submitIndependentConversationInput,
} from "@chapchoo/web-core/conversation";
import { conversationMessageWindow } from "@chapchoo/web-core/conversation-message-types";
import { readConversationMessages } from "@chapchoo/web-core/conversation-messages";
import {
  conversationApi,
  conversationMessageApi,
} from "@chapchoo/web-core/conversation-rpc";
import {
  harnessSupplySaveResult,
  readHarnessSupply,
  saveHarnessSupply,
} from "@chapchoo/web-core/conversation-supply-rpc";
import {
  conversationAnswer,
  conversationReadAnchor,
  conversationReadInputAnchor,
  conversationReadInteger,
  conversationSource,
  harnessSupplyChoice,
  nativeTarget,
} from "@chapchoo/web-core/conversation-types";
import { invalidResponse } from "@chapchoo/web-core/errors";
import { instructionEvidence } from "@chapchoo/web-core/instruction-evidence";
import { call } from "@chapchoo/web-core/rpc";
import { z } from "zod";
import { procedure, router } from "@/shared/server/trpc";

const id = z.string().min(1).max(128);
const operation = z
  .object({ agentId: id, conversationId: id, requestId: id })
  .strict();
const modelTarget = z
  .object({
    conversationId: id,
    launchOperationId: id,
    native: z
      .object({
        snapshotId: z.string().min(1).max(512),
        nativeSessionId: z.string().min(1).max(512),
      })
      .strict(),
  })
  .strict();
const receiptPosition = z
  .object({
    receiptId: id,
    order: conversationReadInteger.pipe(z.bigint().positive()),
  })
  .strict();

const inputAttemptKey = z
  .object({
    agentId: id,
    conversationId: id.optional(),
    snapshotId: z.string().max(512).optional(),
    requestId: id,
    operationId: id.optional(),
  })
  .strict();

export const conversationsRouter = router({
  notificationState: procedure
    .input(
      z
        .object({
          teamId: id,
          agentId: id.optional(),
        })
        .strict(),
    )
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) => {
          const read = ctx.backend.conversations.readNotificationState.bind(
            ctx.backend.conversations,
          );
          const first = await call(
            read,
            { ...input, afterAgentId: void 0, limit: 100 },
            token,
          );
          const agents = [...first.agents];
          const cursors = new Set<string>();
          let afterAgentId = first.nextAgentId;
          while (afterAgentId) {
            if (cursors.has(afterAgentId)) {
              return invalidResponse();
            }
            cursors.add(afterAgentId);
            const page = await call(
              read,
              { ...input, afterAgentId, limit: 100 },
              token,
            );
            agents.push(...page.agents);
            afterAgentId = page.nextAgentId;
          }
          return { agents, unreadTotal: first.unreadTotal };
        }),
      ),
    ),
  advanceReadPosition: procedure
    .input(
      z
        .object({
          scope: z.object({ agentId: id, conversationId: id }).strict(),
          through: receiptPosition.optional(),
          visible: z
            .object({ first: receiptPosition, last: receiptPosition })
            .strict()
            .optional(),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.conversations.advanceReadPosition.bind(
              ctx.backend.conversations,
            ),
            { ...input, through: input.through, visible: input.visible },
            token,
          ),
        ),
      ),
    ),
  setAgentMute: procedure
    .input(
      z
        .object({
          agentId: id,
          muted: z.boolean(),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.conversations.setAgentMute.bind(
              ctx.backend.conversations,
            ),
            input,
            token,
          ),
        ),
      ),
    ),

  readCallCaptions: procedure
    .input(
      z
        .object({ agentId: id, conversationId: id, tabId: id, callId: id })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.conversations.readCallCaptions.bind(
              ctx.backend.conversations,
            ),
            input,
            token,
          ),
        ),
      ),
    ),
  exchangeCallOffer: procedure
    .input(
      z
        .object({
          agentId: id,
          conversationId: id,
          tabId: id,
          callId: id,
          sdp: z
            .string()
            .min(1)
            .max(48 * 1024),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.conversations.exchangeCallOffer.bind(
              ctx.backend.conversations,
            ),
            input,
            token,
          ),
        ),
      ),
    ),
  callLease: procedure
    .input(
      z
        .object({
          agentId: id,
          conversationId: id,
          tabId: id,
          action: z.discriminatedUnion("type", [
            z.object({ type: z.literal("start"), attemptId: id }).strict(),
            z.object({ type: z.literal("renew"), callId: id }).strict(),
            z.object({ type: z.literal("end"), callId: id }).strict(),
          ]),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) => {
          const { action, ...scope } = input;
          const op =
            action.type === "start"
              ? { startAttemptId: action.attemptId }
              : action.type === "renew"
                ? { renewCallId: action.callId }
                : { endCallId: action.callId };
          const result = await call(
            ctx.backend.conversations.callLease.bind(ctx.backend.conversations),
            { ...scope, ...op },
            token,
          );
          if (result.admitted) {
            return {
              type: "admitted" as const,
              callId: result.admitted.callId,
              remainingMs: Number(result.admitted.remainingMs),
            };
          }
          if (result.current) {
            return {
              type: "current" as const,
              callId: result.current.callId,
              remainingMs: Number(result.current.remainingMs),
            };
          }
          if (result.busy) {
            return { type: "busy" as const };
          }
          if (result.retired) {
            return { type: "retired" as const };
          }
          return invalidResponse();
        }),
      ),
    ),
  systemPrompt: procedure
    .input(z.object({ agentId: id, conversationId: id }).strict())
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) => {
          const { prompt } = await call(
            ctx.backend.conversations.systemPrompt.bind(
              ctx.backend.conversations,
            ),
            { agentId: input.agentId },
            token,
          );
          const evidence = prompt
            ? instructionEvidence(
                prompt,
                { agentId: input.agentId },
                invalidResponse,
              )
            : null;
          return evidence?.conversationId === input.conversationId
            ? evidence
            : null;
        }),
      ),
    ),
  model: procedure
    .input(z.object({ agentId: id }).strict())
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.conversations.model.bind(ctx.backend.conversations),
            input,
            token,
          ),
        ),
      ),
    ),
  saveModel: procedure
    .input(
      z
        .object({
          agentId: id,
          target: modelTarget,
          requestId: id,
          expectedRequestId: id.optional(),
          modelId: z.string().min(1).max(256).optional(),
          tuning: z
            .object({
              effort: z.string().min(1).max(256).optional(),
              speed: z
                .union([z.literal(1), z.literal(2), z.literal(3)])
                .optional(),
              permissionMode: z
                .union([z.literal(1), z.literal(2), z.literal(3)])
                .optional(),
            })
            .strict()
            .optional(),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.conversations.saveModel.bind(ctx.backend.conversations),
            { ...input, tuning: input.tuning },
            token,
          ),
        ),
      ),
    ),
  modelSaveResult: procedure
    .input(z.object({ agentId: id, requestId: id }).strict())
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.conversations.modelSaveResult.bind(
              ctx.backend.conversations,
            ),
            input,
            token,
          ),
        ),
      ),
    ),
  messages: procedure
    .input(
      z
        .object({
          agentId: id,
          teamId: id,
          expectedConversationId: id.nullable().optional(),
          window: conversationMessageWindow,
        })
        .strict(),
    )
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          readConversationMessages(
            conversationMessageApi(ctx.backend.conversations, token),
            input,
          ),
        ),
      ),
    ),
  activity: procedure
    .input(
      z
        .object({
          agentId: id,
          expectedSnapshotId: z.string().max(512).optional(),
          expectedConversationId: id.optional(),
          inputBefore: conversationReadInputAnchor.optional(),
          knownInputs: z.array(id).max(24).optional(),
          checkInputs: z.array(id).max(25).optional(),
          stop: z
            .object({
              requestId: id,
              conversationId: id,
              snapshotId: z.string().min(1).max(512),
            })
            .strict()
            .optional(),
        })
        .strict(),
    )
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          readConversationActivity(
            conversationApi(ctx.backend.conversations, token),
            input,
          ),
        ),
      ),
    ),
  supply: procedure
    .input(z.object({ agentId: id }).strict())
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          readHarnessSupply(ctx.backend.conversations, token, input.agentId),
        ),
      ),
    ),
  supplySaveResult: procedure
    .input(z.object({ agentId: id, requestId: id }).strict())
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          harnessSupplySaveResult(ctx.backend.conversations, token, input),
        ),
      ),
    ),
  saveSupply: procedure
    .input(
      z
        .object({
          agentId: id,
          requestId: id,
          expectedRequestId: id.optional(),
          choice: harnessSupplyChoice,
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          saveHarnessSupply(ctx.backend.conversations, token, input),
        ),
      ),
    ),
  region: procedure
    .input(
      z
        .object({
          agentId: id,
          before: conversationReadAnchor.optional(),
          expectedSnapshotId: z.string().max(512).optional(),
          expectedConversationId: id.optional(),
          known: z
            .array(
              z
                .object({
                  key: z.string().max(1024),
                  updatedOrdinal: conversationReadInteger.pipe(
                    z.bigint().nonnegative(),
                  ),
                })
                .strict(),
            )
            .max(24)
            .optional(),
          inputBefore: conversationReadInputAnchor.optional(),
          knownInputs: z.array(id).max(24).optional(),
          checkInputs: z.array(id).max(25).optional(),
          stop: z
            .object({
              requestId: id,
              conversationId: id,
              snapshotId: z.string().min(1).max(512),
            })
            .strict()
            .optional(),
        })
        .strict(),
    )
    .query(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          readConversationRegion(
            conversationApi(ctx.backend.conversations, token),
            input,
          ),
        ),
      ),
    ),
  send: procedure
    .input(
      z
        .object({
          agentId: id,
          conversationId: id.optional(),
          snapshotId: z.string().max(512).optional(),
          requestId: id,
          budgetMs: z.number().int().min(1).max(30_000),
          retryParent: inputAttemptKey.optional(),
          uploadIds: z.array(id).min(1).max(16).optional(),
          text: z
            .string()
            .refine((text) => Boolean(text.trim()) && !text.includes("\0")),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          submitIndependentConversationInput(
            conversationApi(ctx.backend.conversations, token),
            { ...input, expiresAt: Date.now() + input.budgetMs },
            () => ctx.signal.throwIfAborted(),
          ),
        ),
      ),
    ),
  readInputAttempt: procedure.input(inputAttemptKey).query(({ ctx, input }) =>
    attempt(() =>
      ctx.session.authenticated((token) =>
        conversationApi(ctx.backend.conversations, token).readInputAttempt({
          key: independentInputKey(input),
        }),
      ),
    ),
  ),
  closeInputAttempt: procedure
    .input(inputAttemptKey)
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          conversationApi(ctx.backend.conversations, token).closeInputAttempt({
            key: independentInputKey(input),
            target: independentInputTarget(input.snapshotId),
            operationId: input.operationId,
          }),
        ),
      ),
    ),
  inputAcceptance: procedure.input(operation).query(({ ctx, input }) =>
    attempt(() =>
      ctx.session.authenticated(async (token) => {
        const result = await call(
          ctx.backend.conversations.inputResult.bind(ctx.backend.conversations),
          input,
          token,
        );
        return result.acceptance ?? null;
      }),
    ),
  ),
  deleteInput: procedure
    .input(
      z
        .object({
          source: z
            .object({
              agentId: id,
              conversationId: id,
              snapshotId: z.string().min(1).max(512).optional(),
            })
            .strict(),
          requestId: id,
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          conversationApi(ctx.backend.conversations, token).deleteInput({
            scope: {
              agentId: input.source.agentId,
              conversationId: input.source.conversationId,
              target: input.source.snapshotId
                ? { snapshotId: input.source.snapshotId }
                : { notStarted: {} },
            },
            requestId: input.requestId,
          }),
        ),
      ),
    ),
  retryInput: procedure
    .input(
      z
        .object({
          source: z
            .object({
              agentId: id,
              conversationId: id,
              snapshotId: z.string().min(1).max(512).optional(),
            })
            .strict(),
          originalInputId: id,
          originalRequestId: id,
          requestId: id,
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          conversationApi(ctx.backend.conversations, token).retryInput({
            scope: {
              agentId: input.source.agentId,
              conversationId: input.source.conversationId,
              target: input.source.snapshotId
                ? { snapshotId: input.source.snapshotId }
                : { notStarted: {} },
            },
            originalInputId: input.originalInputId,
            originalRequestId: input.originalRequestId,
            requestId: input.requestId,
          }),
        ),
      ),
    ),
  answer: procedure
    .input(
      z
        .object({
          source: conversationSource,
          target: nativeTarget,
          responderToken: id,
          requestId: id,
          answer: conversationAnswer,
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          submitConversationAnswer(
            conversationApi(ctx.backend.conversations, token),
            input,
          ),
        ),
      ),
    ),
  answerResult: procedure.input(operation).query(({ ctx, input }) =>
    attempt(() =>
      ctx.session.authenticated(async (token) => {
        const result = await conversationApi(
          ctx.backend.conversations,
          token,
        ).answerResult(input);
        return {
          delivery: result.acceptance
            ? answerDelivery(result.acceptance.delivery)
            : void 0,
        };
      }),
    ),
  ),
  stop: procedure
    .input(
      operation.extend({
        target: z.object({ source: nativeTarget, workId: id }).strict(),
      }),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) => ({
          observation: stopObservation(
            await conversationApi(ctx.backend.conversations, token).stop(input),
          ),
        })),
      ),
    ),
  stopResult: procedure.input(operation).query(({ ctx, input }) =>
    attempt(() =>
      ctx.session.authenticated(async (token) => {
        const { receipt } = await conversationApi(
          ctx.backend.conversations,
          token,
        ).stopResult(input);
        return { observation: receipt && stopObservation(receipt) };
      }),
    ),
  ),
});
