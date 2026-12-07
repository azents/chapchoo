# RPC Clients and Service Ownership

## Generated RPC clients

`proto/chapchoo/*.proto` are the Rust/Node contract sources. Rust generation
uses vendored protoc at build time; committed Node output is reproduced with:

```sh
bash scripts/generate-rpc-clients.sh
bash scripts/check-rpc.sh
```

The RPC gate verifies generation, strict client compilation and live Node-to-Rust calls
against both disposable database engines. It requires pnpm/Node and `psql`,
plus the [PostgreSQL test prerequisite](backend.md#quality-checks). Missing prerequisites fail.
The Node package is server-side only: browsers do not speak gRPC or hold backend
credentials in JavaScript storage.

## RPC service ownership

The account wire services are domain-scoped: Authentication and
PersonalPreferences are common to Client/Admin; Client exposes AccountLifecycle,
TeamManagement and InvitationManagement, while Admin exposes Installation,
AccountGrants, DisplayDefaults and the narrow current-administrator
AdminWorkspaces Team listing/creation contract. Generated callers must use those contracts;
the former broad Auth/General/Admin RPC service names are replaced, not aliases.
The service union deduplicates shared registrations. Bundled web selections use
independent explicit `CHAPCHOO_GENERAL_BACKEND_URL` and
`CHAPCHOO_ADMIN_BACKEND_URL`, even if both intentionally identify one union.
`serve --groups --web general` selects web-only execution without DB/key access.
