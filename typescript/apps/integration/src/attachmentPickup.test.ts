import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { credentials, Metadata } from "@grpc/grpc-js";
import { AuthenticationClient } from "@chapchoo/rpc-client/accounts";
import {
  Action,
  AgentsClient,
  ComputersClient,
  Connectivity,
  Phase,
  Power,
} from "@chapchoo/rpc-client/computers";
import {
  ChatAttachmentUploadClient,
  ConversationsClient,
  MessageRole,
} from "@chapchoo/rpc-client/conversations";
import { Assembly } from "@chapchoo/testenv/assembly";
import { nativeConversation } from "@chapchoo/testenv/nativeConversation";
import { lifecycleReady, poll } from "./readiness.ts";
import type {
  ClientUnaryCall,
  requestCallback,
  CallOptions,
} from "@grpc/grpc-js";
import type {
  ChatUploadReceipt,
  MessagePageFrame,
} from "@chapchoo/rpc-client/conversations";

function required(key: string): string {
  const value = process.env[key];
  if (!value) throw new Error(`Missing disposable fixture setting: ${key}`);
  return value;
}

void test(
  "attached Send wakes a stopped Hosted Computer, delivers ordered originals, and accepts an Agent attachment",
  { timeout: 300_000 },
  async (context) => {
    const assembly = await Assembly.createDockerIntegration({
      endpoint: required("CHAPCHOO_TEST_ATTACHMENT_ENDPOINT"),
      caBundle: required("CHAPCHOO_TEST_ATTACHMENT_CA"),
      accessKey: required("CHAPCHOO_TEST_ATTACHMENT_ACCESS"),
      secretKey: required("CHAPCHOO_TEST_ATTACHMENT_SECRET"),
    });
    const { docker, generalRpcEndpoint: endpoint } = assembly;
    const transport = credentials.createInsecure();
    const options = { "grpc.enable_retries": 0 };
    const auth = new AuthenticationClient(endpoint, transport, options);
    const conversations = new ConversationsClient(endpoint, transport, options);
    const agents = new AgentsClient(endpoint, transport, options);
    const computers = new ComputersClient(endpoint, transport, options);
    const uploads = new ChatAttachmentUploadClient(
      endpoint,
      transport,
      options,
    );
    const starting = nativeConversation(assembly, {
      existingCodexPath: "/opt/chapchoo/codex-fixture",
    });
    context.after(async () => {
      try {
        await (await starting.catch(() => undefined))?.close();
      } finally {
        auth.close();
        agents.close();
        computers.close();
        conversations.close();
        uploads.close();
        await assembly.close();
      }
    });
    assert.ok(docker);
    const selected = await starting;
    const initial = await poll(
      selected.current,
      (state) => {
        assert.equal(state.startup?.failed, undefined, "Fixture launch failed");
        return state.startup?.sessionReady !== undefined;
      },
      context.signal,
    );
    const conversationId = initial.conversation?.conversationId;
    const snapshotId = initial.startup?.sessionReady?.snapshotId;
    assert.ok(conversationId && snapshotId);
    const initialExecution = (await selected.systemPrompt()).prompt
      ?.executionId;
    assert.ok(initialExecution, "Missing initial execution evidence");
    const scope = { agentId: selected.agentId, conversationId };
    const metadata = new Metadata();
    const call = <I, O>(
      method: (
        request: I,
        metadata: Metadata,
        options: CallOptions,
        callback: requestCallback<O>,
      ) => ClientUnaryCall,
      input: I,
    ): Promise<O> =>
      new Promise((resolve, reject) => {
        method(
          input,
          metadata,
          { deadline: Date.now() + 15_000 },
          (error, value) => {
            if (error || value === undefined) {
              reject(
                new Error(
                  `Fixture RPC failed (${error?.code ?? "missing"}); payload withheld`,
                ),
              );
            } else resolve(value);
          },
        );
      });
    const login = await call(
      auth.passwordLogin.bind(auth),
      assembly.administrator,
    );
    metadata.set("authorization", `Bearer ${login.token}`);
    const getComputer = async () =>
      (await call(agents.get.bind(agents), { agentId: selected.agentId }))
        .computer;
    const before = await getComputer();
    assert.ok(before);
    const stopId = "stop-before-attachment-send";
    await call(computers.requestLifecycle.bind(computers), {
      agentId: selected.agentId,
      requestId: stopId,
      expectedRequestId: before.requestId,
      action: Action.ACTION_STOP,
    });
    const stopped = (computer: Awaited<ReturnType<typeof getComputer>>) =>
      computer?.requestId === stopId &&
      computer.phase === Phase.PHASE_COMPLETED &&
      computer.power === Power.POWER_STOPPED &&
      computer.connector === Connectivity.CONNECTIVITY_DISCONNECTED;
    await poll(getComputer, stopped, context.signal, 45_000);
    const gif = Buffer.from(
      "47494638396101000100800000000000ffffff2c00000000010001000002024401003b",
      "hex",
    );
    const binary = Buffer.alloc(70 * 1024, Buffer.from([0, 1, 255, 7, 4, 8]));
    const upload = (
      displayName: string,
      bytes: Buffer,
      conversationId: string,
    ): Promise<ChatUploadReceipt> =>
      new Promise((resolve, reject) => {
        const stream = uploads.upload(
          metadata,
          { deadline: Date.now() + 20_000 },
          (error, value) => {
            if (error || value === undefined) {
              reject(
                new Error(
                  `Fixture Upload failed (${error?.code ?? "missing"}); payload withheld`,
                ),
              );
            } else resolve(value);
          },
        );
        stream.on("error", (error) =>
          reject(new Error("Fixture Upload stream failed", { cause: error })),
        );
        stream.write({
          header: {
            ...scope,
            conversationId,
            displayName,
            declaredBytes: BigInt(bytes.length),
          },
        });
        for (let offset = 0; offset < bytes.length; offset += 32 * 1024) {
          stream.write({ content: bytes.subarray(offset, offset + 32 * 1024) });
        }
        stream.end({ complete: {} });
      });
    const first = await upload("ordered-first.gif", gif, "");
    assert.equal(first.conversationId, conversationId);
    const second = await upload(
      "ordered-second.bin",
      binary,
      first.conversationId,
    );
    assert.equal(second.conversationId, conversationId);
    const preview = (attachmentId: string, messageId?: string) =>
      call(uploads.readPreview.bind(uploads), {
        scope,
        attachmentId,
        messageId,
      });
    const pngSignature = Buffer.from("89504e470d0a1a0a", "hex");
    const beforeSend = await preview(first.uploadId);
    assert.deepEqual(beforeSend.png.subarray(0, 8), pngSignature);
    await assert.rejects(preview(second.uploadId), /\(5\)/);
    assert.ok(stopped(await getComputer()), "Upload alone must not wake");
    assert.equal(
      await selected.pendingInputs(),
      0,
      "Upload alone must not enqueue",
    );
    const body = Buffer.from("  첨부 fixture: verify saved bytes.\n");
    const requestId = "actual-hosted-attached-send";
    const send = {
      piece: {
        ...scope,
        requestId,
        target: { snapshotId },
        totalBytes: body.length,
        offset: 0,
        content: body,
      },
      uploadIds: [second.uploadId, first.uploadId],
    };
    const submit = () =>
      call(conversations.submitAttachedInput.bind(conversations), send);
    const accepted = (await submit()).accepted;
    assert.ok(accepted);
    const messages = async () => {
      const frames: AsyncIterable<MessagePageFrame> =
        conversations.readMessagePage(
          { scope, limit: 25, cachedHead: undefined },
          metadata,
        );
      const contents: Uint8Array[] = [];
      let region: MessagePageFrame["region"];
      for await (const frame of frames) {
        if (frame.region) region = frame.region;
        if (frame.body) contents.push(frame.body.content);
      }
      assert.ok(region);
      const bodies = Buffer.concat(contents);
      let offset = 0;
      return region.messages.map((message) => {
        const content = bodies.subarray(
          offset,
          offset + Number(message.totalBytes),
        );
        offset += content.length;
        assert.equal(BigInt(content.length), message.totalBytes);
        return { ...message, content };
      });
    };
    const receipts = async () =>
      (await messages()).filter(
        (item) => item.sourceInputRequestId === requestId,
      );
    const diagnose =
      (stage: string) =>
      async (cause: unknown): Promise<never> => {
        const [computer, state, input, diagnostics] = await Promise.allSettled([
          getComputer(),
          selected.current(),
          call(conversations.inputResult.bind(conversations), {
            ...scope,
            requestId,
          }),
          selected.diagnostics(),
        ]);
        const current = computer.status === "fulfilled" ? computer.value : null;
        const observed = state.status === "fulfilled" ? state.value : null;
        const delivery = input.status === "fulfilled" ? input.value : null;
        throw new Error(
          `Waiting for ${stage}: ${JSON.stringify({
            queueStart: current?.requestId === accepted.id,
            action: current?.action,
            phase: current?.phase,
            power: current?.power,
            connector: current?.connector,
            snapshotChanged: observed?.conversation?.snapshotId !== snapshotId,
            startupReady: observed?.startup?.sessionReady != null,
            startupFailed: observed?.startup?.failed != null,
            failed: delivery?.failed,
            ownership: delivery?.ownership,
            possibleForwarding: delivery?.delivery?.possibleForwarding != null,
          })}; ${diagnostics.status === "fulfilled" ? diagnostics.value : "fixture diagnostics unavailable"}`,
          { cause },
        );
      };
    // A cold Start and Codex resume use the normal native readiness budget.
    // Measure attachment delivery from the ready successor, not Send.
    await poll(
      async () => {
        const computer = await getComputer();
        if (computer?.requestId !== accepted.id) return false;
        if (!lifecycleReady(computer, accepted.id, Power.POWER_RUNNING, true)) {
          return false;
        }
        const [state, prompt] = await Promise.all([
          selected.current(),
          selected.systemPrompt(),
        ]);
        assert.equal(state.startup?.failed, undefined, "Fixture resume failed");
        return (
          state.startup?.sessionReady?.snapshotId === snapshotId &&
          prompt.prompt != null &&
          prompt.prompt.executionId !== initialExecution &&
          prompt.prompt.appliedTarget?.snapshotId === snapshotId
        );
      },
      Boolean,
      context.signal,
    ).catch(diagnose("queue-owned native readiness"));
    const [receipt] = await poll(
      receipts,
      (items) => items.length === 1,
      context.signal,
      45_000,
    ).catch(diagnose("attached receipt after native readiness"));
    assert.ok(receipt);
    assert.equal(receipt.role, MessageRole.MESSAGE_ROLE_USER);
    assert.equal(receipt.sourceInputId, accepted.id);
    assert.deepEqual(
      receipt.attachments.map(({ id, displayName, hasSavedPreview }) => [
        id,
        displayName,
        hasSavedPreview,
      ]),
      [
        [second.uploadId, "ordered-second.bin", false],
        [first.uploadId, "ordered-first.gif", true],
      ],
    );
    await assert.rejects(preview(first.uploadId), /\(5\)/);
    assert.deepEqual(
      (await preview(first.uploadId, receipt.id)).png,
      beforeSend.png,
    );
    const resumed = await getComputer();
    assert.equal(resumed?.requestId, accepted.id);
    assert.equal(resumed.action, Action.ACTION_START);
    assert.deepEqual(receipt.content, body);
    assert.deepEqual(
      await docker.attachmentReceiptDigests(await docker.current()),
      [binary, gif].map((bytes) =>
        createHash("sha256").update(bytes).digest("hex"),
      ),
    );
    assert.deepEqual((await submit()).accepted, accepted);
    assert.equal((await receipts()).length, 1);
    assert.equal(await selected.pendingInputs(), 0);
    const publications = async () =>
      (await messages()).filter(
        (item) => item.role === MessageRole.MESSAGE_ROLE_AGENT,
      );
    const [publication] = await poll(
      publications,
      (items) => items.length === 1,
      context.signal,
      45_000,
    );
    assert.ok(publication && publication.receiptOrder > receipt.receiptOrder);
    const [returned] = publication.attachments;
    assert.ok(
      returned?.hasSavedPreview && publication.attachments.length === 1,
    );
    assert.equal(returned.displayName, "fixture-agent-return.gif");
    await assert.rejects(preview(returned.id, receipt.id), /\(5\)/);
    assert.deepEqual(
      (await preview(returned.id, publication.id)).png.subarray(0, 8),
      pngSignature,
    );
    const original = async (
      messageId: string,
      attachmentId: string,
      probe = false,
    ) => {
      const result = uploads.readOriginal(
        { scope, messageId, attachmentId, probe },
        metadata,
        { deadline: Date.now() + 15_000 },
      );
      const chunks: Buffer[] = [];
      let offset = 0n;
      let type: string | undefined;
      const frames: AsyncIterable<
        import("@chapchoo/rpc-client/conversations").ChatOriginalChunk
      > = result;
      for await (const frame of frames) {
        type ??= frame.rasterContentType;
        assert.equal(frame.offset, offset);
        chunks.push(frame.content);
        offset += BigInt(frame.content.length);
      }
      return { content: Buffer.concat(chunks), frames: chunks.length, type };
    };
    const readBinary = await original(receipt.id, second.uploadId);
    assert.deepEqual(readBinary.content, binary);
    assert.ok(readBinary.frames > 1);
    assert.equal(readBinary.type, "");
    assert.deepEqual(await original(publication.id, returned.id), {
      content: gif,
      frames: 1,
      type: "image/gif",
    });
    await assert.rejects(original(receipt.id, returned.id), { code: 5 });
    assert.deepEqual(await original(publication.id, returned.id, true), {
      content: Buffer.alloc(0),
      frames: 1,
      type: "image/gif",
    });
    assert.deepEqual(
      publication.content,
      Buffer.from("Fixture attachment returned."),
    );
  },
);
