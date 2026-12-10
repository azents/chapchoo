import { invoke } from "@tauri-apps/api/core";

export interface AccountKey {
  installationAddress: string;
  accountId: string;
}

export interface ConnectionAccount {
  accountId: string;
  email: string;
  clientApiUrl: string;
  workspaceId: string | null;
}

export interface ServerConnection {
  installationAddress: string;
  name: string;
  accounts: ConnectionAccount[];
}

export interface Workspace {
  id: string;
  name: string;
}

export interface ValidationTicket {
  ticketId: string;
  installationAddress: string;
  clientApiUrl: string;
}

export const clientConnections = {
  list: (): Promise<ServerConnection[]> => invoke("desktop_client_connections"),
  validate: (address: string): Promise<ValidationTicket> =>
    invoke("desktop_validate_connection", { address }),
  cancel: (ticketId: string): Promise<void> =>
    invoke("desktop_client_cancel_validation", { ticketId }),
  login: (
    ticketId: string,
    email: string,
    password: string,
    expectedAccountId: string | null,
  ): Promise<AccountKey> =>
    invoke("desktop_client_login", {
      ticketId,
      email,
      password,
      expectedAccountId,
    }),
  rename: (installationAddress: string, name: string): Promise<void> =>
    invoke("desktop_client_rename_server", { installationAddress, name }),
  remove: (
    installationAddress: string,
    accountId: string | null,
  ): Promise<void> =>
    invoke("desktop_client_disconnect", { installationAddress, accountId }),
  workspaces: (key: AccountKey): Promise<Workspace[]> =>
    invoke("desktop_client_workspaces", { key }),
  selectWorkspace: (key: AccountKey, workspaceId: string): Promise<void> =>
    invoke("desktop_client_select_workspace", { key, workspaceId }),
};

const errors: Record<string, string> = {
  invalid_address: "Enter a valid Chapchoo installation address.",
  secure_transport_required: "Enter an HTTPS address.",
  installation_unavailable: "Chapchoo could not reach this address.",
  unsupported_installation:
    "This server does not advertise a supported desktop connection.",
  client_unavailable: "Chapchoo could not verify the advertised Client API.",
  validation_expired: "Verify the address again to sign in.",
  signing_in: "Sign-in is already in progress.",
  invalid_credentials: "Check your email and password and try again.",
  different_account: "Sign in using the email for this connection.",
  sign_in_required: "Sign in again to recover this connection.",
  account_removed: "This connection was removed from this Mac.",
  session_changed: "The account session changed. Try again.",
  keychain:
    "Allow Chapchoo to access this account in Keychain, then try again.",
  storage: "Chapchoo could not access saved connections.",
  transport: "Chapchoo could not reach the server. Try again.",
  access_denied: "This workspace is unavailable to your account.",
  invalid_input: "Check the value and try again.",
  mac_unavailable:
    "Chapchoo could not verify this Mac as an execution environment.",
  workspace_unavailable:
    "The Agent workspace could not be prepared. Retry the same save.",
  model_attempt_pending:
    "Retry the previous model connection details to confirm its result.",
};

export function connectionErrorKind(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error && error.cause === "model_attempt_pending") {
    return error.cause;
  }
  if (error && typeof error === "object" && "validation" in error) {
    return typeof error.validation === "string" ? error.validation : "";
  }
  return "";
}

export function connectionError(error: unknown): string {
  const kind = connectionErrorKind(error);
  return Object.hasOwn(errors, kind)
    ? (errors[kind] ?? "Chapchoo could not complete this request.")
    : "Chapchoo could not complete this request.";
}
