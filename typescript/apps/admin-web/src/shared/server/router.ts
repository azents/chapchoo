import "server-only";
import { attempt } from "@chapchoo/web-core/boundary";
import { displayPatchPayload } from "@chapchoo/web-core/display";
import { invalidResponse } from "@chapchoo/web-core/errors";
import { validHandle } from "@chapchoo/web-core/handle";
import { call } from "@chapchoo/web-core/rpc";
import {
  display,
  grant,
  grants,
  team,
  teams,
} from "@chapchoo/web-core/validation";
import { z } from "zod";
import { authRouter } from "@/shared/server/auth";
import { computersRouter } from "@/shared/server/computers";
import { displayInput, displayPatch } from "@/shared/server/displayInput";
import { inventoryInput } from "@/shared/server/inventory";
import { procedure, router } from "@/shared/server/trpc";
import type { IssuedGrant } from "@chapchoo/web-core/browser";

const email = z.object({ email: z.string().min(1).max(320) }).strict();
const revoke = z.object({ grantId: z.string().min(1).max(128) }).strict();
const lifetimeDays = z.number().int().positive();
const lifetimeUpdate = z
  .object({
    expectedRevision: z.bigint().nonnegative(),
    validity: lifetimeDays.nullable().optional(),
    absolute: lifetimeDays.nullable().optional(),
  })
  .strict();

function lifetimeEdit(days?: number | null) {
  if (days === void 0) {
    return void 0;
  }
  return days === null ? { clear: {} } : { days: BigInt(days) };
}

function issued(value: IssuedGrant): IssuedGrant {
  if (value.grant == null || !/^[A-Za-z0-9_-]{43}$/.test(value.proof)) {
    return invalidResponse();
  }
  grant(value.grant);
  let url: URL;
  try {
    url = new URL(value.url);
  } catch {
    return invalidResponse();
  }
  if (
    !["https:", "http:"].includes(url.protocol) ||
    url.username ||
    url.password
  ) {
    return invalidResponse();
  }
  // This newly issued bearer link is an intentional management result, unlike
  // login-session credentials, which never leave the server auth boundary.
  return value;
}

export const appRouter = router({
  workspaces: router({
    handleAvailable: procedure
      .input(z.object({ handle: z.string().refine(validHandle) }).strict())
      .query(({ ctx, input }) =>
        attempt(() =>
          ctx.session.authenticated(
            async (token) =>
              (
                await call(
                  ctx.backend.adminWorkspaces.checkHandle.bind(
                    ctx.backend.adminWorkspaces,
                  ),
                  input,
                  token,
                )
              ).available,
          ),
        ),
      ),
    list: procedure.query(({ ctx }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) =>
          teams(
            await call(
              ctx.backend.adminWorkspaces.listTeams.bind(
                ctx.backend.adminWorkspaces,
              ),
              {},
              token,
            ),
          ),
        ),
      ),
    ),
    create: procedure
      .input(
        z
          .object({
            name: z.string().trim().min(1).max(120),
            handle: z.string().min(3).max(16).refine(validHandle),
          })
          .strict(),
      )
      .mutation(({ ctx, input }) =>
        attempt(() =>
          ctx.session.authenticated(async (token) =>
            team(
              await call(
                ctx.backend.adminWorkspaces.createTeam.bind(
                  ctx.backend.adminWorkspaces,
                ),
                input,
                token,
              ),
            ),
          ),
        ),
      ),
  }),
  computers: computersRouter,
  auth: authRouter,
  sessionLifetimes: router({
    read: procedure.query(({ ctx }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.installation.sessionLifetimePolicy.bind(
              ctx.backend.installation,
            ),
            {},
            token,
          ),
        ),
      ),
    ),
    update: procedure.input(lifetimeUpdate).mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.installation.updateSessionLifetimePolicy.bind(
              ctx.backend.installation,
            ),
            {
              expectedRevision: input.expectedRevision,
              validity: lifetimeEdit(input.validity),
              absolute: lifetimeEdit(input.absolute),
            },
            token,
          ),
        ),
      ),
    ),
  }),
  attachmentLimits: router({
    read: procedure.query(({ ctx }) =>
      attempt(() =>
        ctx.session.authenticated((token) =>
          call(
            ctx.backend.installation.chatAttachmentLimits.bind(
              ctx.backend.installation,
            ),
            {},
            token,
          ),
        ),
      ),
    ),
    update: procedure
      .input(
        z
          .object({
            fileBytes: z
              .number()
              .int()
              .positive()
              .max(25 * 1024 * 1024),
            messageBytes: z
              .number()
              .int()
              .positive()
              .max(100 * 1024 * 1024),
            count: z.number().int().positive().max(10),
          })
          .strict()
          .refine(({ fileBytes, messageBytes }) => fileBytes <= messageBytes),
      )
      .mutation(({ ctx, input }) =>
        attempt(() =>
          ctx.session.authenticated((token) =>
            call(
              ctx.backend.installation.updateChatAttachmentLimits.bind(
                ctx.backend.installation,
              ),
              {
                fileBytes: BigInt(input.fileBytes),
                messageBytes: BigInt(input.messageBytes),
                count: BigInt(input.count),
              },
              token,
            ),
          ),
        ),
      ),
  }),
  displayDefaults: router({
    read: procedure.query(({ ctx }) =>
      attempt(() =>
        ctx.session.authenticated(async () =>
          display(
            await call(
              ctx.backend.personalPreferences.displayDefaults.bind(
                ctx.backend.personalPreferences,
              ),
              {},
            ),
          ),
        ),
      ),
    ),
    update: procedure
      .input(displayPatch)
      .mutation(({ ctx, input }) =>
        attempt(() =>
          ctx.session.authenticated(async (token) =>
            display(
              await call(
                ctx.backend.displayDefaults.updateDisplayDefaults.bind(
                  ctx.backend.displayDefaults,
                ),
                displayPatchPayload(input),
                token,
              ),
            ),
          ),
        ),
      ),
  }),
  setup: router({
    status: procedure.query(({ ctx }) =>
      attempt(() =>
        call(
          ctx.backend.installation.setupStatus.bind(ctx.backend.installation),
          {},
        ),
      ),
    ),
    initialize: procedure
      .input(
        z
          .object({
            installationProof: z.string().min(1).max(256),
            email: z.string().min(1).max(320),
            password: z.string().min(1).max(64),
            display: displayInput.partial().optional(),
          })
          .strict(),
      )
      .mutation(({ ctx, input }) =>
        attempt(async () =>
          ctx.session.acceptAuthentication(
            await call(
              ctx.backend.installation.initialize.bind(
                ctx.backend.installation,
              ),
              {
                ...input,
                display: input.display
                  ? displayPatchPayload(input.display)
                  : void 0,
              },
            ),
          ),
        ),
      ),
  }),
  signupGrants: router({
    list: procedure
      .input(inventoryInput)
      .query(({ ctx, input }) =>
        attempt(() =>
          ctx.session.authenticated(async (token) =>
            grants(
              await call(
                ctx.backend.accountGrants.listSignupGrants.bind(
                  ctx.backend.accountGrants,
                ),
                { offset: input.offset, limit: input.limit },
                token,
              ),
            ),
          ),
        ),
      ),
    issue: procedure
      .input(email)
      .mutation(({ ctx, input }) =>
        attempt(() =>
          ctx.session.authenticated(async (token) =>
            issued(
              await call(
                ctx.backend.accountGrants.issueSignupGrant.bind(
                  ctx.backend.accountGrants,
                ),
                input,
                token,
              ),
            ),
          ),
        ),
      ),
    revoke: procedure.input(revoke).mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) => {
          await call(
            ctx.backend.accountGrants.revokeSignupGrant.bind(
              ctx.backend.accountGrants,
            ),
            input,
            token,
          );
          return { completed: true };
        }),
      ),
    ),
  }),
  resetGrants: router({
    list: procedure
      .input(inventoryInput)
      .query(({ ctx, input }) =>
        attempt(() =>
          ctx.session.authenticated(async (token) =>
            grants(
              await call(
                ctx.backend.accountGrants.listPasswordResets.bind(
                  ctx.backend.accountGrants,
                ),
                { offset: input.offset, limit: input.limit },
                token,
              ),
            ),
          ),
        ),
      ),
    issue: procedure
      .input(email)
      .mutation(({ ctx, input }) =>
        attempt(() =>
          ctx.session.authenticated(async (token) =>
            issued(
              await call(
                ctx.backend.accountGrants.issuePasswordReset.bind(
                  ctx.backend.accountGrants,
                ),
                input,
                token,
              ),
            ),
          ),
        ),
      ),
    revoke: procedure.input(revoke).mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) => {
          await call(
            ctx.backend.accountGrants.revokePasswordReset.bind(
              ctx.backend.accountGrants,
            ),
            input,
            token,
          );
          return { completed: true };
        }),
      ),
    ),
  }),
});

export type AppRouter = typeof appRouter;
