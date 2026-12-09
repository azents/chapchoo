// Exact file exchange on the owned Disposable Provider acceptance Computer.
import assert from "node:assert/strict";
import { Buffer } from "node:buffer";
import console from "node:console";
import { createHash } from "node:crypto";
import { Metadata, status } from "@grpc/grpc-js";
import { Action, Connectivity, Power } from "../dist/generated/computers.js";
import { MessageRole } from "../dist/generated/conversations.js";

async function startNativeConversation({
  conversations,
  agentId,
  token,
  poll,
  call,
}) {
  const seed = Buffer.from("Start the disposable attachment conversation.");
  const { accepted } = await call(
    conversations,
    "submitInput",
    {
      agentId,
      requestId: "attachment-fixture-text",
      target: { notStarted: {} },
      totalBytes: seed.length,
      offset: 0,
      content: seed,
    },
    token,
  );
  assert.ok(accepted, "Initial text was not accepted");
  console.info("Provider acceptance: initial text accepted");
  const native = await poll(
    () => call(conversations, "current", { agentId }, token),
    (value) => {
      assert.equal(value.startup?.failed, undefined, "Native setup failed");
      return (
        value.startup?.sessionReady?.snapshotId &&
        value.conversation?.conversationId
      );
    },
    "native startup",
  );
  console.info("Provider acceptance: ordinary native startup settled");
  return { native, accepted };
}

export async function exchangeHostedAttachments({
  agents,
  computers,
  conversations,
  uploads,
  agentId,
  token,
  poll,
  call,
  lifecycleReady,
  observeNativeDigests,
  verifyMount,
  setAdmission,
}) {
  const r = (owner, method, value) => call(owner, method, value, token);
  const read = () => r(agents, "get", { agentId });
  const metadata = new Metadata();
  metadata.set("authorization", `Bearer ${token}`);
  const { native, accepted: seed } = await startNativeConversation({
    conversations,
    agentId,
    token,
    poll,
    call,
  });
  assert.ok(
    native.attachmentUploadAvailable,
    "Qualified attachment admission is unavailable",
  );
  const scope = { agentId, conversationId: native.conversation.conversationId };
  const messages = async () => {
    const contents = [];
    let region;
    for await (const frame of conversations.readMessagePage(
      { scope, limit: 25 },
      metadata,
    )) {
      if (frame.region) {
        region = frame.region;
      }
      if (frame.body) {
        contents.push(frame.body.content);
      }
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
  await poll(
    messages,
    (items) =>
      items.some(
        (item) =>
          item.role === MessageRole.MESSAGE_ROLE_USER &&
          item.sourceInputId === seed.id,
      ),
    "seed text receipt",
  );
  console.info(
    "Provider acceptance: ordinary text receipt persisted before Stop",
  );
  const target = { snapshotId: native.startup.sessionReady.snapshotId };
  const lifecycle = async (action, requestId, expectedRequestId) =>
    await r(computers, "requestLifecycle", {
      agentId,
      action,
      requestId,
      expectedRequestId,
    });
  const stopped = (value, id) =>
    lifecycleReady(value, Power.POWER_STOPPED) &&
    value.computer?.connector === Connectivity.CONNECTIVITY_DISCONNECTED &&
    value.computer.requestId === id;
  const stopId = "stop-for-attachments";
  await lifecycle(
    Action.ACTION_STOP,
    stopId,
    (await read()).computer.requestId,
  );
  await poll(
    read,
    (value) => stopped(value, stopId),
    "stopped qualified Computer",
  );
  const gif = Buffer.from(
    "47494638396101000100800000000000ffffff2c00000000010001000002024401003b",
    "hex",
  );
  const binary = Buffer.alloc(70 * 1024, Buffer.from([0, 1, 255, 7, 4, 8]));
  const upload = (displayName, bytes) =>
    new Promise((resolve, reject) => {
      const stream = uploads.upload(
        metadata,
        { deadline: Date.now() + 20_000 },
        (error, result) =>
          error
            ? reject(
                Object.assign(new Error("Upload failed; response withheld"), {
                  code: error.code,
                }),
              )
            : resolve(result),
      );
      stream.on("error", (error) =>
        reject(
          Object.assign(new Error("Upload stream failed"), {
            code: error.code,
          }),
        ),
      );
      stream.write({
        header: { ...scope, displayName, declaredBytes: BigInt(bytes.length) },
      });
      for (let i = 0; i < bytes.length; i += 32 * 1024) {
        stream.write({ content: bytes.subarray(i, i + 32 * 1024) });
      }
      stream.end({ complete: {} });
    });
  if (setAdmission) {
    await setAdmission(false);
    await assert.rejects(upload("no-admission.gif", gif), {
      code: status.FAILED_PRECONDITION,
    });
    assert.ok(
      stopped(await read(), stopId),
      "A denied upload must not wake the Computer",
    );
    await setAdmission(true);
  }
  const first = await upload("ordered-first.gif", gif);
  if (setAdmission) {
    console.info(
      "Provider acceptance: split Admin closed and reopened actual upload admission",
    );
  }
  const second = await upload("ordered-second.bin", binary);
  assert.equal(first.conversationId, scope.conversationId);
  assert.equal(second.conversationId, scope.conversationId);
  assert.ok(
    stopped(await read(), stopId),
    "Uploads must not wake the Computer",
  );
  const requestId = "actual-hosted-attached-send";
  const body = Buffer.from("  첨부 fixture: verify saved bytes.\n");
  const draft = {
    piece: {
      ...scope,
      requestId,
      target,
      totalBytes: body.length,
      offset: 0,
      content: body,
    },
    uploadIds: [second.uploadId, first.uploadId],
  };
  const submit = () => r(conversations, "submitAttachedInput", draft);
  const { accepted } = await submit();
  assert.ok(accepted);
  await poll(
    read,
    (value) =>
      lifecycleReady(value, Power.POWER_RUNNING) &&
      value.computer.connector === Connectivity.CONNECTIVITY_CONNECTED &&
      value.computer.requestId === accepted.id &&
      value.computer.action === Action.ACTION_START,
    "the existing attached Send wake",
  );
  await verifyMount();
  const receipt = await poll(
    async () =>
      (await messages()).find(
        (item) => item.sourceInputRequestId === requestId,
      ),
    Boolean,
    "user attachment receipt",
  );
  assert.equal(receipt.role, MessageRole.MESSAGE_ROLE_USER);
  assert.equal(receipt.sourceInputId, accepted.id);
  assert.deepEqual(
    receipt.attachments.map((item) => item.id),
    draft.uploadIds,
  );
  assert.deepEqual(receipt.content, body);
  assert.deepEqual(
    await observeNativeDigests(),
    [binary, gif].map((bytes) =>
      createHash("sha256").update(bytes).digest("hex"),
    ),
  );
  assert.deepEqual((await submit()).accepted, accepted);
  assert.equal(
    (await messages()).filter((item) => item.sourceInputRequestId === requestId)
      .length,
    1,
  );
  assert.equal((await read()).computer.requestId, accepted.id);
  const publication = await poll(
    async () =>
      (await messages()).find(
        (item) =>
          item.role === MessageRole.MESSAGE_ROLE_AGENT &&
          item.attachments.length > 0,
      ),
    Boolean,
    "Agent attachment publication",
  );
  assert.ok(publication.receiptOrder > receipt.receiptOrder);
  assert.equal(publication.attachments.length, 1);
  const returned = publication.attachments[0];
  assert.equal(returned.displayName, "fixture-agent-return.gif");
  assert.ok(returned.hasSavedPreview);
  const original = async (messageId, attachmentId) => {
    let offset = 0n;
    const chunks = [];
    for await (const frame of uploads.readOriginal(
      { scope, messageId, attachmentId },
      metadata,
      { deadline: Date.now() + 15_000 },
    )) {
      assert.equal(frame.offset, offset);
      chunks.push(frame.content);
      offset += BigInt(frame.content.length);
    }
    return Buffer.concat(chunks);
  };
  assert.deepEqual(await original(receipt.id, second.uploadId), binary);
  assert.deepEqual(await original(publication.id, returned.id), gif);
  await assert.rejects(original(receipt.id, returned.id), {
    code: status.NOT_FOUND,
  });
  assert.equal((await read()).computer.requestId, accepted.id);
  const finalStop = "stop-before-original-check";
  await lifecycle(Action.ACTION_STOP, finalStop, accepted.id);
  await poll(read, (value) => stopped(value, finalStop), "second owned Stop");
  await assert.rejects(original(publication.id, returned.id), {
    code: status.FAILED_PRECONDITION,
  });
  assert.ok(
    stopped(await read(), finalStop),
    "Original lookup must not wake the Computer",
  );
  return finalStop;
}
