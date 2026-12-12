// One retained-volume assertion inside the existing disposable Kubernetes lifecycle.
import console from "node:console";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
const execute = promisify(execFile);

export function storageReentry(kubeconfig, namespace, computerId) {
  if (!kubeconfig || !namespace) {
    throw new Error("Owned cluster storage inputs are required");
  }
  async function kubectl(args) {
    try {
      const result = await execute(
        "kubectl",
        ["--kubeconfig", kubeconfig, "-n", namespace, ...args],
        { timeout: 15000, maxBuffer: 1024 * 1024 },
      );
      return result.stdout;
    } catch {
      console.info(
        args[0] === "get"
          ? "Provider acceptance: failed to observe Computer Pods"
          : "Provider acceptance: failed to execute storage check",
      );
      throw new Error(
        "Owned cluster storage verification failed; output withheld",
      );
    }
  }
  async function pod() {
    // The Connector can reach Control before the kubelet publishes the
    // container status. Observe readiness before issuing a single exec.
    const deadline = Date.now() + 30_000;
    do {
      const response = JSON.parse(await kubectl(["get", "pods", "-o", "json"]));
      const candidates = response.items.filter(
        (item) =>
          item.metadata?.annotations?.["chapchoo.com/computer"] ===
            computerId && !item.metadata?.deletionTimestamp,
      );
      if (candidates.length > 1) {
        console.info("Provider acceptance: multiple current Computer Pods");
        throw new Error("Expected one owned current Computer Pod");
      }
      const [current] = candidates;
      const status = current?.status;
      if (
        status?.phase === "Running" &&
        status.containerStatuses?.some(
          (container) =>
            container.name === "computer-connector" &&
            container.ready &&
            container.state?.running,
        )
      ) {
        return current.metadata.name;
      }
      if (["Failed", "Succeeded"].includes(status?.phase)) {
        break;
      }
      await delay(200);
    } while (Date.now() < deadline);
    console.info("Provider acceptance: Computer Pod did not become ready");
    throw new Error("Expected a running, ready Computer Connector");
  }
  const proof =
    "/workspace/.chapchoo-native/project-source/fsGroup-reentry-proof";
  return {
    async attachmentDigests() {
      const observed = await kubectl([
        "exec",
        await pod(),
        "-c",
        "computer-connector",
        "--",
        "cat",
        "/workspace/attachment-receipt-fixture",
      ]);
      const digests = observed.trim().split(/\r?\n/);
      if (
        digests.length !== 2 ||
        !digests.every((value) => /^[a-f0-9]{64}$/.test(value))
      ) {
        throw new Error("Missing deterministic native receipt digests");
      }
      return digests;
    },
    async seed() {
      const first = await pod();
      // This test owns this disposable Computer and its sole reserved PVC.
      // Persist the observed fsGroup mode before Stop so drivers that skip a
      // repeated chown still exercise the same restoration boundary.
      await kubectl([
        "exec",
        first,
        "-c",
        "computer-connector",
        "--",
        "sh",
        "-ec",
        `umask 077; mkdir -p /workspace/.chapchoo-native/project-source; printf 'retained-storage-proof' > '${proof}'; chmod 2770 /workspace/.chapchoo-native/project-source`,
      ]);
      return first;
    },
    async verify(previous) {
      const current = await pod();
      if (current === previous) {
        throw new Error("Stop/Start did not replace the physical Computer Pod");
      }
      const observed = await kubectl([
        "exec",
        current,
        "-c",
        "computer-connector",
        "--",
        "sh",
        "-c",
        `test "$(cat '${proof}')" = retained-storage-proof && stat -c '%a' /workspace/.chapchoo-native/project-source`,
      ]);
      if (observed.trim() !== "700") {
        throw new Error(
          "Restored private storage was not admitted with mode 0700",
        );
      }
    },
  };
}
