// Real disposable-cluster/Standalone acceptance through generated product contracts.
// Arguments contain only endpoints, identities and private file paths, never credentials.
import { readFile } from "node:fs/promises";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import process from "node:process";
import console from "node:console";
import { randomBytes } from "node:crypto";
import { Buffer } from "node:buffer";
import { storageReentry } from "./storage-reentry.mjs";
import { exchangeHostedAttachments } from "./hosted-attachment-journey.mjs";
import { ObservationDeadline, observeStop } from "./observe-stop.mjs";
import { AuthenticationsClient } from "../dist/generated/authentication.js";
import { setTimeout as delay } from "node:timers/promises";
import { credentials, Metadata, status } from "@grpc/grpc-js";
import {
  ChatAttachmentUploadClient,
  ConversationsClient,
} from "../dist/generated/conversations.js";
import {
  ChangeScope,
  ClientChangesClient,
  InstallationClient,
  TeamManagementClient,
  ChatBlobSetting,
} from "../dist/generated/accounts.js";
import {
  AgentsClient,
  ComputersClient,
  ProviderCatalogClient,
  Action,
  Power,
  Connectivity,
  Phase,
} from "../dist/generated/computers.js";
import {
  ProviderAuthenticationClient,
  ProviderKind,
} from "../dist/generated/control.js";
const [endpoint, registrationKey, proofFile, saFile, wrongAudienceFile] =
  process.argv.slice(2);
const [
  kubeconfig,
  computerNamespace,
  mountEvidenceNamespace,
  journey,
  adminEndpoint,
  controlEndpoint,
] = process.argv.slice(7);
if (
  !/^(127\.0\.0\.1|localhost):\d+$/.test(endpoint ?? "") ||
  !registrationKey ||
  !proofFile
) {
  throw new Error("Explicit disposable acceptance inputs required");
}
const options = { "grpc.enable_retries": 0 };
const clients = [];
function client(Type, address = endpoint) {
  const value = new Type(address, credentials.createInsecure(), options);
  clients.push(value);
  return value;
}
function call(instance, method, value, token) {
  const metadata = new Metadata();
  if (token) {
    metadata.set("authorization", `Bearer ${token}`);
  }
  return new Promise((resolve, reject) =>
    instance[method](
      value,
      metadata,
      { deadline: Date.now() + 15000 },
      (error, result) => {
        if (error) {
          console.info(
            `Provider acceptance: ${method} returned gRPC ${Number(error.code)}`,
          );
          reject(
            Object.assign(
              new Error(`Acceptance ${method} failed; response withheld`),
              { code: error.code },
            ),
          );
        } else {
          resolve(result);
        }
      },
    ),
  );
}
function check(value, message) {
  if (!value) {
    throw new Error(message);
  }
}
async function poll(read, ready, label = "lifecycle or mount") {
  const deadline = Date.now() + 120000;
  while (Date.now() < deadline) {
    const value = await read();
    if (ready(value)) {
      return value;
    }
    await delay(200);
  }
  throw new ObservationDeadline(
    `Acceptance observation deadline exceeded: ${label}`,
  );
}
async function observedSavedMount() {
  // Assert ordinary authenticated reports in the disposable database.
  // The test does not seed evidence or reproduce the runtime guard.
  const statement = `SELECT count(*) FROM chat_kubernetes_pinned_mounts pin
    JOIN computers c ON c.id=pin.computer_id
    JOIN chat_kubernetes_provider_mount_samples p ON p.computer_id=c.id
    JOIN chat_kubernetes_connector_mount_samples s ON s.computer_id=c.id
    WHERE c.desired_state='RUNNING' AND c.current_execution_id=p.execution_id
      AND p.execution_id=s.execution_id AND p.pod_uid=s.pod_uid
      AND p.pvc_uid=pin.pvc_uid AND s.ext4_root=pin.ext4_root
      AND NOT pin.quarantined`;
  try {
    const { stdout } = await promisify(execFile)(
      "kubectl",
      [
        "--kubeconfig",
        kubeconfig,
        "-n",
        mountEvidenceNamespace,
        "exec",
        "deployment/postgres",
        "--",
        "psql",
        "-XAt",
        "-v",
        "ON_ERROR_STOP=1",
        "-U",
        "fixture",
        "-d",
        "chapchoo",
        "-c",
        statement,
      ],
      { timeout: 10_000, maxBuffer: 16_384 },
    );
    return stdout.trim() === "1";
  } catch {
    throw new Error("Owned mount evidence observation failed; output withheld");
  }
}
async function denied(operation) {
  try {
    await operation();
  } catch (error) {
    check(
      [status.PERMISSION_DENIED, status.UNAUTHENTICATED].includes(error.code),
      "Wrong rejection class",
    );
    return;
  }
  throw new Error("Forbidden authentication was accepted");
}
try {
  check(
    !controlEndpoint ||
      (/^127\.0\.0\.1:\d+$/.test(controlEndpoint) && Boolean(adminEndpoint)),
    "Expected a disposable Control port forward",
  );
  const auth = client(
    ProviderAuthenticationClient,
    controlEndpoint ?? endpoint,
  );
  const configuration = {
    registrationKey,
    name: "Acceptance",
    kind: ProviderKind.PROVIDER_KIND_KUBERNETES,
    capabilities: { create: true, start: true, stop: true, restart: true },
  };
  // The cluster wrapper forwards only this diagnostic prefix on failure.
  const exchange = (phase, request) => {
    console.info(`Provider acceptance: exchange phase: ${phase}`);
    return call(auth, "exchange", request);
  };
  await denied(() =>
    exchange("reject missing evidence", {
      configuration,
      requestId: "network-trust",
    }),
  );
  if (saFile) {
    const serviceAccountToken = (await readFile(saFile, "utf8")).trim();
    const exchangeId = `${Date.now()}:reviewed-acceptance`;
    const good = await exchange("initial service account exchange", {
      configuration,
      requestId: exchangeId,
      serviceAccountToken,
    });
    check(
      good.key?.issuedAt && good.key?.expiresAt && good.key?.token,
      "Provider credential envelope absent",
    );
    const expiry =
      Number(good.key.expiresAt.seconds) - Number(good.key.issuedAt.seconds);
    check(expiry === 900, "Provider key validity is not fifteen minutes");
    const recovered = await exchange("recover original exchange", {
      configuration,
      requestId: exchangeId,
      serviceAccountToken,
    });
    check(
      recovered.key?.token === good.key.token &&
        recovered.providerId === good.providerId,
      "Exchange recovery changed credential",
    );
    await denied(() =>
      exchange("reject foreign Provider", {
        configuration: {
          ...configuration,
          registrationKey: "unpermitted-provider",
        },
        requestId: "foreign-id",
        serviceAccountToken,
      }),
    );
    if (wrongAudienceFile) {
      const wrongAudience = (await readFile(wrongAudienceFile, "utf8")).trim();
      await denied(() =>
        exchange("reject wrong audience", {
          configuration,
          requestId: "wrong-audience",
          serviceAccountToken: wrongAudience,
        }),
      );
    }
  }
  check(
    !adminEndpoint ||
      (/^127\.0\.0\.1:\d+$/.test(adminEndpoint) && journey === "attachments"),
    "Expected a disposable Admin port forward",
  );
  const installation = client(InstallationClient, adminEndpoint ?? endpoint);
  const teams = client(TeamManagementClient);
  const agents = client(AgentsClient);
  const computers = client(ComputersClient);
  const catalog = client(ProviderCatalogClient);
  const authentications = client(AuthenticationsClient);
  const email = `acceptance-${randomBytes(8).toString("hex")}@example.invalid`;
  const session = await call(installation, "initialize", {
    installationProof: (await readFile(proofFile, "utf8")).trim(),
    email,
    password: `Aa1!${randomBytes(24).toString("base64url")}`,
  });
  const team = (await call(teams, "listTeams", {}, session.token)).items[0];
  check(team, "Personal team absent");
  const providers = await poll(
    () => call(catalog, "list", { limit: 20 }, session.token),
    (result) => result.items.length > 0,
  );
  check(
    providers.items.length === 1,
    "Isolated fixture must have one Provider",
  );
  const providerId = providers.items[0]?.id;
  check(
    providerId && providerId !== registrationKey,
    "Canonical Provider identity absent",
  );
  const image = (
    await call(agents, "listProfileImages", { limit: 20 }, session.token)
  ).items[0];
  check(image, "Profile catalogue item absent");
  const key = Buffer.from("disposable-acceptance-key");
  let authenticationId;
  try {
    const registered = await call(
      authentications,
      "registerKey",
      {
        scope: { personal: {} },
        requestId: "acceptance-key",
        name: "Acceptance only",
        key,
      },
      session.token,
    );
    authenticationId = registered.record?.authenticationId;
    check(authenticationId, "Explicit authentication is required");
  } finally {
    key.fill(0);
  }
  const created = await call(
    agents,
    "create",
    {
      requestId: "create",
      providerId,
      authenticationId,
      name: "Authentication acceptance",
      teamId: team.id,
      handle: "auth-acceptance",
      profileImageId: image.id,
      paletteKey: "sage",
    },
    session.token,
  );
  check(created.agent, "Agent not allocated");
  const agentId = created.agent.id;
  const conversations = journey ? client(ConversationsClient) : undefined;
  if (journey) {
    check(
      ["attachments", "native-text"].includes(journey) &&
        mountEvidenceNamespace &&
        kubeconfig,
      "Missing owned attachment fixture",
    );
    await call(
      conversations,
      "saveSupply",
      {
        agentId,
        requestId: "attachment-fixture-supply",
        supply: { existingCodexPath: "/opt/chapchoo/codex-fixture" },
      },
      session.token,
    );
  }
  const read = () => call(agents, "get", { agentId }, session.token);
  const ready = (value, power) => {
    check(
      value.computer?.phase !== Phase.PHASE_BLOCKED,
      "Lifecycle blocked; mutation not replayed",
    );
    return (
      value.computer?.power === power &&
      value.computer?.phase === Phase.PHASE_COMPLETED
    );
  };
  // In split acceptance Control owns the Connector. After readiness a
  // missing cross-process hint must fail this journey, never pass by polling.
  const metadata = new Metadata();
  metadata.set("authorization", `Bearer ${session.token}`);
  const watch = client(ClientChangesClient).watch({}, metadata, {
    deadline: Date.now() + 120000,
  });
  try {
    const hints = watch[Symbol.asyncIterator]();
    check(
      (await hints.next()).value?.scope === ChangeScope.CHANGE_SCOPE_READY,
      "Client change subscription unavailable",
    );
    for (;;) {
      const value = await read();
      if (
        ready(value, Power.POWER_RUNNING) &&
        value.computer?.connector === Connectivity.CONNECTIVITY_CONNECTED
      ) {
        break;
      }
      let hint;
      do {
        hint = await hints.next();
        check(
          !hint.done,
          "Change subscription ended before Connector admission",
        );
      } while (
        hint.value.scope !== ChangeScope.CHANGE_SCOPE_AGENT ||
        !hint.value.agentIds.includes(agentId)
      );
    }
  } finally {
    watch.cancel();
  }
  console.info(
    "Provider acceptance: authenticated, created and Connector connected",
  );
  const storage = kubeconfig
    ? storageReentry(kubeconfig, computerNamespace, created.agent.computer.id)
    : undefined;
  const previousPod = await storage?.seed();
  if (storage) {
    console.info("Provider acceptance: seeded private storage");
  }
  if (mountEvidenceNamespace) {
    await poll(observedSavedMount, Boolean);
    console.info("Provider acceptance: initial reports pinned the saved mount");
  }
  let priorToDelete = "start";
  if (journey === "attachments") {
    let setAdmission;
    if (adminEndpoint) {
      const view = await call(
        installation,
        "chatBlobSettings",
        {},
        session.token,
      );
      check(
        view.locationBound,
        "Split Client did not establish the first binding",
      );
      let revision = view.revision;
      setAdmission = async (enabled) => {
        const saved = await call(
          installation,
          "updateChatBlobSettings",
          {
            expectedRevision: revision,
            edits: [
              {
                field: ChatBlobSetting.CHAT_BLOB_SETTING_ADMISSION,
                set: String(enabled),
              },
            ],
          },
          session.token,
        );
        check(
          saved.revision === revision + 1n && saved.locationBound,
          "Split Admin revision or binding changed unexpectedly",
        );
        revision = saved.revision;
      };
      await setAdmission(true);
    }
    priorToDelete = await exchangeHostedAttachments({
      agents,
      computers,
      conversations,
      uploads: client(ChatAttachmentUploadClient),
      agentId,
      token: session.token,
      poll,
      call,
      lifecycleReady: ready,
      setAdmission,
      observeNativeDigests: storage.attachmentDigests,
      verifyMount: async () => {
        await storage.verify(previousPod);
        await poll(observedSavedMount, Boolean, "replacement saved mount");
      },
    });
    console.info(
      "Provider acceptance: stopped upload, one wake, exact delivery and Agent original verified",
    );
  } else {
    await observeStop({
      request: () =>
        call(
          computers,
          "requestLifecycle",
          {
            agentId,
            requestId: "stop",
            expectedRequestId: "create",
            action: Action.ACTION_STOP,
          },
          session.token,
        ),
      read,
      poll,
      ready,
      report: console.info,
    });
    console.info("Provider acceptance: Computer stopped");
    await call(
      computers,
      "requestLifecycle",
      {
        agentId,
        requestId: "start",
        expectedRequestId: "stop",
        action: Action.ACTION_START,
      },
      session.token,
    );
    await poll(
      read,
      (value) =>
        ready(value, Power.POWER_RUNNING) &&
        value.computer?.connector === Connectivity.CONNECTIVITY_CONNECTED,
    );
    console.info("Provider acceptance: replacement Connector connected");
    if (storage) {
      await storage.verify(previousPod);
      console.info(
        "Provider acceptance: actual fsGroup volume reentry preserves private storage",
      );
    }
    if (mountEvidenceNamespace) {
      await poll(observedSavedMount, Boolean);
      console.info(
        "Provider acceptance: replacement Connector paired with the retained mount",
      );
    }
  }
  await call(
    computers,
    "requestLifecycle",
    {
      agentId,
      requestId: "delete",
      expectedRequestId: priorToDelete,
      action: Action.ACTION_DELETE,
    },
    session.token,
  );
  await poll(async () => {
    try {
      await read();
      return false;
    } catch (error) {
      if (error.code === status.NOT_FOUND) {
        return true;
      }
      throw error;
    }
  }, Boolean);
  console.info(
    "Provider acceptance: stop/start/delete completed; no secret output",
  );
} finally {
  for (const value of clients) {
    value.close();
  }
}
