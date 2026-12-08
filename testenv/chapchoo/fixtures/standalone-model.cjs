/* Disposable loopback Responses fixture for the macOS native integration test. */
const { createServer } = require("node:http");
const { zstdDecompressSync } = require("node:zlib");

const labels = ["first-fixture", "second-fixture"];
const approvals = process.argv.includes("--approval");
const files = process.argv.includes("--attachments");
if (approvals) labels.push("stop-fixture");
const firstRequests = new Map();

function reply(response, label, model, stage, tools) {
  const result = {
    id: `resp_${label}_${stage}`,
    object: "response",
    created_at: 0,
    model,
    status: "completed",
    output: [],
    usage: {
      input_tokens: 1,
      input_tokens_details: { cached_tokens: 0 },
      output_tokens: 1,
      output_tokens_details: { reasoning_tokens: 0 },
      total_tokens: 2,
    },
  };
  const events = [
    {
      type: "response.created",
      response: { ...result, status: "in_progress" },
    },
  ];
  if (stage !== "done") {
    const shell = stage === "approval";
    const namespace = tools.some((tool) => tool.name === "mcp__chapchoo");
    const execCommand = tools.some((tool) => tool.name === "exec_command");
    const name = shell
      ? execCommand
        ? "exec_command"
        : "shell_command"
      : namespace
        ? "send"
        : "mcp__chapchoo__send";
    const args = JSON.stringify(
      shell
        ? {
            [execCommand ? "cmd" : "command"]:
              "/usr/bin/printf 'desktop fixture'",
            sandbox_permissions: "require_escalated",
            justification: "Confirm the desktop's native approval path.",
          }
        : {
            action: "finish",
            message: `Hello from ${label}`,
            ...(files && label === "first-fixture"
              ? { files: ["published.png", "published.txt"] }
              : {}),
          },
    );
    const token = shell ? "shell" : "send";
    const item = {
      type: "function_call",
      id: `fc_${token}_${label}`,
      call_id: `call_${token}_${label}`,
      name,
      arguments: args,
      status: "completed",
      ...(!shell && namespace ? { namespace: "mcp__chapchoo" } : {}),
    };
    events.push(
      {
        type: "response.output_item.added",
        output_index: 0,
        item: { ...item, arguments: "", status: "in_progress" },
      },
      {
        type: "response.function_call_arguments.delta",
        output_index: 0,
        item_id: item.id,
        delta: args,
      },
      {
        type: "response.function_call_arguments.done",
        output_index: 0,
        item_id: item.id,
        arguments: args,
      },
      { type: "response.output_item.done", output_index: 0, item },
    );
    result.output = [item];
  }
  events.push({ type: "response.completed", response: result });
  response.setHeader("content-type", "text/event-stream");
  response.end(
    events
      .map(
        (event, index) =>
          `event: ${event.type}\ndata: ${JSON.stringify({ ...event, sequence_number: index + 1 })}\n\n`,
      )
      .join(""),
  );
}

async function handle(request, response) {
  if (request.method === "GET" && request.url?.startsWith("/v1/models")) {
    response.setHeader("content-type", "application/json");
    response.end('{"data":[],"models":[]}');
    return;
  }
  if (request.method !== "POST" || request.url !== "/v1/responses") {
    response.writeHead(404).end();
    return;
  }
  const chunks = [];
  let bytes = 0;
  for await (const chunk of request) {
    bytes += chunk.length;
    if (bytes > 4 * 1024 * 1024) {
      response.writeHead(413).end();
      return;
    }
    chunks.push(chunk);
  }
  const raw = Buffer.concat(chunks);
  const data = JSON.parse(
    request.headers["content-encoding"] === "zstd"
      ? zstdDecompressSync(raw, { maxOutputLength: 4 * 1024 * 1024 })
      : raw,
  );
  const label = labels.find(
    (value) =>
      request.headers.authorization === `Bearer synthetic-connection-${value}`,
  );
  if (!label) {
    response.writeHead(401).end();
    return;
  }
  const outputs = data.input.filter(
    (item) => item.type === "function_call_output",
  );
  const callReturned = (kind) =>
    outputs.some((item) => item.call_id === `call_${kind}_${label}`);
  const stage = callReturned("send")
    ? "done"
    : approvals && label !== "second-fixture" && !callReturned("shell")
      ? "approval"
      : "reply";
  const finish = () => {
    process.stdout.write(`${label} ${stage}\n`);
    reply(response, label, data.model, stage, data.tools);
  };
  if (approvals || outputs.length > 0) {
    finish();
    return;
  }
  // In the overlap scenario neither reply is released until both Agents are running.
  firstRequests.set(label, finish);
  if (firstRequests.size === labels.length) {
    for (const send of firstRequests.values()) send();
    firstRequests.clear();
  }
}

const server = createServer((request, response) => {
  handle(request, response).catch(() => response.writeHead(400).end());
});
server.listen(0, "127.0.0.1", () => {
  process.stdout.write(`127.0.0.1:${server.address().port}\n`);
});
