import "server-only";
import { attempt } from "@chapchoo/web-core/boundary";
import { GitHubWire as Wire } from "@chapchoo/web-core/github-tools";
import { githubOperations } from "@chapchoo/web-core/github-tools";
import { call } from "@chapchoo/web-core/rpc";
import { z } from "zod";
import { procedure, router } from "@/shared/server/trpc";

export const githubToolsRouter = router({
  command: procedure
    .input(
      z
        .object({
          operation: z.enum(
            Object.keys(githubOperations) as [
              keyof typeof githubOperations,
              ...(keyof typeof githubOperations)[],
            ],
          ),
          payload: z.array(z.number().int().min(0).max(255)).max(65_536),
        })
        .strict(),
    )
    .mutation(({ ctx, input }) =>
      attempt(() =>
        ctx.session.authenticated(async (token) => {
          const agents = ctx.backend.agents;
          const payload = Uint8Array.from(input.payload);
          switch (input.operation) {
            case "integration_result": {
              const request =
                Wire.AgentIntegrationResultRequest.decode(payload);
              const result = await call(
                agents.integrationResult.bind(agents),
                request,
                token,
              );
              return Array.from(
                Wire.AgentIntegrationResult.encode(result).finish(),
              );
            }
            case "get_pat": {
              const request = Wire.AgentRequest.decode(payload);
              const response = await call(
                agents.getGitHubPat.bind(agents),
                request,
                token,
              );
              return Array.from(
                Wire.AgentGitHubPatSelection.encode(response).finish(),
              );
            }
            case "register_pat": {
              const request = Wire.RegisterGitHubPatRequest.decode(payload);
              const response = await call(
                agents.registerGitHubPat.bind(agents),
                { ...request, token: Buffer.from(request.token) },
                token,
              );
              return Array.from(Wire.GitHubPatGrant.encode(response).finish());
            }
            case "list_pats": {
              const request = Wire.GitHubPatPageRequest.decode(payload);
              const response = await call(
                agents.listGitHubPatGrants.bind(agents),
                request,
                token,
              );
              return Array.from(Wire.GitHubPatGrants.encode(response).finish());
            }
            case "change_pat": {
              const request = Wire.ChangeGitHubPatRequest.decode(payload);
              const response = await call(
                agents.changeGitHubPat.bind(agents),
                request,
                token,
              );
              return Array.from(
                Wire.AgentIntegrationReceipt.encode(response).finish(),
              );
            }
            case "get_app": {
              const request = Wire.AgentRequest.decode(payload);
              const response = await call(
                agents.getGitHubApp.bind(agents),
                request,
                token,
              );
              return Array.from(
                Wire.AgentGitHubAppSelection.encode(response).finish(),
              );
            }
            case "save_app": {
              const request = Wire.SaveGitHubAppRequest.decode(payload);
              const response = await call(
                agents.saveGitHubApp.bind(agents),
                { ...request, clientSecret: Buffer.from(request.clientSecret) },
                token,
              );
              return Array.from(
                Wire.GitHubAppRegistration.encode(response).finish(),
              );
            }
            case "withdraw_app": {
              const request = Wire.WithdrawGitHubAppRequest.decode(payload);
              await call(agents.withdrawGitHubApp.bind(agents), request, token);
              return [];
            }
            case "list_apps": {
              const request = Wire.GitHubAppsRequest.decode(payload);
              const response = await call(
                agents.listGitHubApps.bind(agents),
                request,
                token,
              );
              return Array.from(Wire.GitHubApps.encode(response).finish());
            }
            case "list_grants": {
              const request = Wire.GitHubAppGrantsRequest.decode(payload);
              const response = await call(
                agents.listGitHubAppGrants.bind(agents),
                request,
                token,
              );
              return Array.from(Wire.GitHubAppGrants.encode(response).finish());
            }
            case "start_device": {
              const request = Wire.StartGitHubDeviceRequest.decode(payload);
              const response = await call(
                agents.startGitHubDevice.bind(agents),
                request,
                token,
              );
              return Array.from(
                Wire.GitHubDeviceSession.encode(response).finish(),
              );
            }
            case "device_status": {
              const request = Wire.GitHubDeviceRequest.decode(payload);
              const response = await call(
                agents.gitHubDeviceStatus.bind(agents),
                request,
                token,
              );
              return Array.from(
                Wire.GitHubDeviceSession.encode(response).finish(),
              );
            }
            case "poll_device": {
              const request = Wire.GitHubDeviceRequest.decode(payload);
              const response = await call(
                agents.pollGitHubDevice.bind(agents),
                request,
                token,
              );
              return Array.from(
                Wire.GitHubDeviceSession.encode(response).finish(),
              );
            }
            case "cancel_device": {
              const request = Wire.GitHubDeviceRequest.decode(payload);
              const response = await call(
                agents.cancelGitHubDevice.bind(agents),
                request,
                token,
              );
              return Array.from(
                Wire.GitHubDeviceSession.encode(response).finish(),
              );
            }
            case "scope_choices": {
              const request = Wire.GitHubScopeChoicesRequest.decode(payload);
              const response = await call(
                agents.gitHubScopeChoices.bind(agents),
                {
                  ...request,
                  bot: request.bot && {
                    ...request.bot,
                    privateKey: Buffer.from(request.bot.privateKey),
                  },
                },
                token,
              );
              return Array.from(
                Wire.GitHubScopeChoices.encode(response).finish(),
              );
            }
            case "select_app": {
              const request = Wire.SelectGitHubAppRequest.decode(payload);
              const response = await call(
                agents.selectGitHubApp.bind(agents),
                {
                  ...request,
                  bot: request.bot && {
                    ...request.bot,
                    privateKey: Buffer.from(request.bot.privateKey),
                  },
                },
                token,
              );
              return Array.from(
                Wire.AgentIntegrationReceipt.encode(response).finish(),
              );
            }
          }
        }),
      ),
    ),
});
