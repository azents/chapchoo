import * as Wire from "@chapchoo/rpc-client/wire/computers";

export { Wire as GitHubWire };
export type { Scope as GitHubRegistrationScope } from "@chapchoo/rpc-client/wire/authentication";

const empty = {
  decode(payload: Uint8Array) {
    if (payload.length !== 0) throw new Error("Unexpected GitHub response");
    return {};
  },
};

export const githubOperations = {
  integration_result: {
    request: Wire.AgentIntegrationResultRequest,
    response: Wire.AgentIntegrationResult,
  },
  get_pat: {
    request: Wire.AgentRequest,
    response: Wire.AgentGitHubPatSelection,
  },
  register_pat: {
    request: Wire.RegisterGitHubPatRequest,
    response: Wire.GitHubPatGrant,
  },
  list_pats: {
    request: Wire.GitHubPatPageRequest,
    response: Wire.GitHubPatGrants,
  },
  change_pat: {
    request: Wire.ChangeGitHubPatRequest,
    response: Wire.AgentIntegrationReceipt,
  },
  get_app: {
    request: Wire.AgentRequest,
    response: Wire.AgentGitHubAppSelection,
  },
  save_app: {
    request: Wire.SaveGitHubAppRequest,
    response: Wire.GitHubAppRegistration,
  },
  withdraw_app: { request: Wire.WithdrawGitHubAppRequest, response: empty },
  list_apps: { request: Wire.GitHubAppsRequest, response: Wire.GitHubApps },
  list_grants: {
    request: Wire.GitHubAppGrantsRequest,
    response: Wire.GitHubAppGrants,
  },
  start_device: {
    request: Wire.StartGitHubDeviceRequest,
    response: Wire.GitHubDeviceSession,
  },
  device_status: {
    request: Wire.GitHubDeviceRequest,
    response: Wire.GitHubDeviceSession,
  },
  poll_device: {
    request: Wire.GitHubDeviceRequest,
    response: Wire.GitHubDeviceSession,
  },
  cancel_device: {
    request: Wire.GitHubDeviceRequest,
    response: Wire.GitHubDeviceSession,
  },
  scope_choices: {
    request: Wire.GitHubScopeChoicesRequest,
    response: Wire.GitHubScopeChoices,
  },
  select_app: {
    request: Wire.SelectGitHubAppRequest,
    response: Wire.AgentIntegrationReceipt,
  },
};

export type GitHubOperation = keyof typeof githubOperations;
export type GitHubTransport = (
  operation: GitHubOperation,
  request: Uint8Array,
) => Promise<Uint8Array>;

type Request<K extends GitHubOperation> = Parameters<
  (typeof githubOperations)[K]["request"]["encode"]
>[0];
type Response<K extends GitHubOperation> = ReturnType<
  (typeof githubOperations)[K]["response"]["decode"]
>;

export type GitHubClient = <K extends GitHubOperation>(
  operation: K,
  request: Request<K>,
) => Promise<Response<K>>;

export function githubClient(transport: GitHubTransport): GitHubClient {
  return async <K extends GitHubOperation>(
    operation: K,
    request: Request<K>,
  ) => {
    const codec = githubOperations[operation];
    const encoder = codec.request as {
      encode(value: Request<K>): { finish(): Uint8Array };
    };
    const payload = encoder.encode(request).finish();
    return codec.response.decode(
      await transport(operation, payload),
    ) as Response<K>;
  };
}
