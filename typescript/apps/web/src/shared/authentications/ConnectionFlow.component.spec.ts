import { expect, test } from "@playwright/test";
import superjson from "superjson";
import type { Page } from "@playwright/test";
async function mockFlow(
  page: Page,
  uncertain: boolean,
  clockSkew = 0,
): Promise<string[]> {
  const calls: string[] = [];
  const now = Date.now();
  await page.clock.setFixedTime(now + clockSkew);
  await page.route("**/api/trpc/authentications.*", async (route) => {
    const method =
      new URL(route.request().url()).pathname.split(".").at(-1) ?? "";
    calls.push(method);
    let result: unknown;
    if (method === "list") {
      result = { items: [], nextAfter: null };
    } else if (method === "startDevice") {
      result = {
        attemptId: "attempt",
        observedAt: now,
        expiresAt: now + 300000,
        state: {
          type: "pending",
          userCode: "ABCD-EFGH",
          verificationUri: "https://auth.openai.com/codex/device",
          nextCheckAt: now + 6000,
        },
        providerFailure: null,
      };
    } else if (method === "pollDevice") {
      if (uncertain) {
        await route.abort("failed");
        return;
      }
      result = {
        attemptId: "attempt",
        observedAt: now,
        expiresAt: now + 300000,
        state: { type: "registered", authenticationId: "connected" },
        providerFailure: null,
      };
    } else if (method === "deviceStatus") {
      result = {
        attemptId: "attempt",
        observedAt: now,
        expiresAt: now + 300000,
        state: { type: "registered", authenticationId: "connected" },
        providerFailure: null,
      };
    } else if (method === "get") {
      result = {
        id: "connected",
        scope: { type: "personal" },
        kind: "chatgpt",
        name: "Connected fixture",
        accountId: "synthetic",
        email: null,
        planType: null,
        expiresAt: null,
        currentRequestId: "registered",
        createdAt: 1,
        updatedAt: 1,
      };
    } else {
      throw new Error("Unexpected authentication browser fixture method");
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(result) } },
    });
  });
  return calls;
}
async function start(page: Page): Promise<void> {
  await page.goto(
    "/iframe.html?id=authentication-flow--in-place&viewMode=story",
  );
  await page
    .getByRole("button", { name: "Connect account", exact: true })
    .first()
    .click();
  await expect(
    page.getByRole("textbox", { name: "Alias", exact: true }),
  ).toBeEmpty();
  await page
    .getByRole("button", { name: "ChatGPT account", exact: true })
    .click();
  await expect(page.getByText("ABCD-EFGH", { exact: true })).toBeVisible();
  const now = await page.evaluate(() => Date.now());
  await page.clock.install({ time: now });
  await page.clock.pauseAt(now + 1000);
}
test("successful device exchange returns directly to the owning selection without another registration", async ({
  page,
}) => {
  const calls = await mockFlow(page, false);
  await start(page);
  expect(calls.filter((value) => value === "pollDevice")).toHaveLength(0);
  await expect(
    page.getByRole("textbox", { name: "Alias", exact: true }),
  ).toHaveCount(0);
  await page.clock.runFor(5000);
  await expect(
    page.getByRole("status").filter({ hasText: "Selected:" }),
  ).toHaveText("Selected: Connected fixture");
  await page.clock.resume();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(calls.filter((value) => value === "startDevice")).toHaveLength(1);
  expect(calls.filter((value) => value === "pollDevice")).toHaveLength(1);
});
for (const skew of [-20 * 60_000, 20 * 60_000]) {
  test(`automatic device polling tolerates ${skew}ms of browser clock skew`, async ({
    page,
  }) => {
    const calls = await mockFlow(page, false, skew);
    await start(page);
    await expect
      .poll(() => page.getByRole("dialog").innerText())
      .toContain("4:59");
    await page.clock.runFor(4000);
    expect(calls.filter((value) => value === "pollDevice")).toHaveLength(0);
    await page.clock.runFor(1000);
    await expect(
      page.getByRole("status").filter({ hasText: "Selected:" }),
    ).toHaveText("Selected: Connected fixture");
    expect(calls.filter((value) => value === "pollDevice")).toHaveLength(1);
  });
}

test("a lost explicit device advance switches to status recovery without replay", async ({
  page,
}) => {
  const calls = await mockFlow(page, true);
  await start(page);
  await page.clock.runFor(5000);
  await expect
    .poll(() => calls.filter((value) => value === "pollDevice").length)
    .toBe(1);
  await expect(
    page.getByRole("button", { name: "Check connection", exact: true }),
  ).toHaveCount(0);
  expect(calls.filter((value) => value === "pollDevice")).toHaveLength(1);
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Reload", exact: true })
    .click();
  await expect(
    page.getByRole("status").filter({ hasText: "Selected:" }),
  ).toHaveText("Selected: Connected fixture");
  expect(calls.filter((value) => value === "pollDevice")).toHaveLength(1);
  expect(calls.filter((value) => value === "deviceStatus")).toHaveLength(1);
});

test("failed device status read retains the last observation and reloads without replay", async ({
  page,
}) => {
  const calls = await mockFlow(page, false);
  let failedReads = 0;
  await page.route(
    "**/api/trpc/authentications.deviceStatus*",
    async (route) => {
      failedReads += 1;
      if (failedReads === 1) {
        await route.abort("failed");
      } else {
        await route.fallback();
      }
    },
  );
  await start(page);
  const reload = page.getByRole("button", { name: "Reload", exact: true });
  await reload.click();
  await expect(page.getByRole("alert")).toContainText(
    "Could not complete the request",
  );
  await expect(page.getByText("ABCD-EFGH", { exact: true })).toBeVisible();
  await expect(page.getByText("Connecting…", { exact: true })).toHaveCount(0);
  await page.clock.runFor(10_000);
  expect(calls.filter((value) => value === "pollDevice")).toHaveLength(0);
  await reload.click();
  await expect(
    page.getByRole("status").filter({ hasText: "Selected:" }),
  ).toHaveText("Selected: Connected fixture");
  expect(calls.filter((value) => value === "pollDevice")).toHaveLength(0);
});

test("lost cancellation with no receipt observes its known attempt without replay", async ({
  page,
}) => {
  const calls = await mockFlow(page, false);
  let cancels = 0;
  await page.route(
    "**/api/trpc/authentications.cancelDevice",
    async (route) => {
      cancels += 1;
      await route.abort("failed");
    },
  );
  await page.route(
    "**/api/trpc/authentications.requestResult",
    async (route) => {
      await route.fulfill({
        json: {
          result: { data: superjson.serialize({ type: "notObserved" }) },
        },
      });
    },
  );
  await start(page);
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Cancel", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Check request result", exact: true })
    .click();
  await expect(page.getByRole("status")).toHaveText(
    "Selected: Connected fixture",
  );
  expect(cancels).toBe(1);
  expect(calls.filter((value) => value === "deviceStatus")).toHaveLength(1);
  expect(calls.filter((value) => value === "pollDevice")).toHaveLength(0);
});

test("lost key registration response recovers its exact receipt without registering again", async ({
  page,
}) => {
  await mockFlow(page, false);
  let registrations = 0;
  let acceptedRequest: string | null = null;
  await page.route("**/api/trpc/authentications.registerKey", async (route) => {
    registrations += 1;
    const body: unknown = route.request().postDataJSON();
    if (
      !body ||
      typeof body !== "object" ||
      !("json" in body) ||
      !body.json ||
      typeof body.json !== "object" ||
      !("requestId" in body.json) ||
      typeof body.json.requestId !== "string"
    ) {
      throw new Error("A fixture Request ID is required");
    }
    acceptedRequest = body.json.requestId;
    await route.abort("failed");
  });
  await page.route(
    "**/api/trpc/authentications.requestResult",
    async (route) => {
      const body: unknown = route.request().postDataJSON();
      if (
        !body ||
        typeof body !== "object" ||
        !("json" in body) ||
        !body.json ||
        typeof body.json !== "object" ||
        !("requestId" in body.json)
      ) {
        throw new Error("A fixture recovery Request ID is required");
      }
      expect(acceptedRequest).not.toBeNull();
      expect(body.json.requestId).toBe(acceptedRequest);
      await route.fulfill({
        json: {
          result: {
            data: superjson.serialize({
              type: "accepted",
              operation: "registerKey",
              result: { type: "record", authenticationId: "connected" },
              acceptedAt: 1,
            }),
          },
        },
      });
    },
  );
  await page.goto(
    "/iframe.html?id=authentication-flow--in-place&viewMode=story",
  );
  await page
    .getByRole("button", { name: "Connect account", exact: true })
    .first()
    .click();
  await page
    .getByRole("button", { name: "OpenAI API key", exact: true })
    .click();
  await page.getByLabel(/^API key\s*\*?$/).fill("disposable-component-key");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByLabel(/^API key\s*\*?$/)).toHaveCount(0);
  await page
    .getByRole("button", { name: "Check request result", exact: true })
    .click();
  await expect(page.getByRole("status")).toHaveText(
    "Selected: Connected fixture",
  );
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(registrations).toBe(1);
});

test("accepted key with an unavailable detail read stays saved without receipt recovery or another registration", async ({
  page,
}) => {
  const calls = await mockFlow(page, false);
  let registrations = 0;
  let reads = 0;
  await page.route("**/api/trpc/authentications.registerKey", async (route) => {
    registrations += 1;
    await route.fulfill({
      json: {
        result: {
          data: superjson.serialize({
            type: "record",
            authenticationId: "connected",
          }),
        },
      },
    });
  });
  await page.route("**/api/trpc/authentications.get", async (route) => {
    reads += 1;
    await route.fulfill({
      status: 503,
      json: {
        error: {
          json: {
            message: "Unavailable",
            code: -32603,
            data: {
              code: "INTERNAL_SERVER_ERROR",
              path: "authentications.get",
              reason: null,
              httpStatus: 503,
            },
          },
        },
      },
    });
  });
  await page.goto(
    "/iframe.html?id=authentication-flow--in-place&viewMode=story",
  );
  await page
    .getByRole("button", { name: "Connect account", exact: true })
    .first()
    .click();
  await page
    .getByRole("button", { name: "OpenAI API key", exact: true })
    .click();
  await expect(
    page.getByRole("textbox", { name: "Alias", exact: true }),
  ).toBeEmpty();
  await page.getByLabel(/^API key\s*\*?$/).fill("disposable-component-key");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(
    page.getByText(
      "The connection was saved, but could not be loaded for selection. No replacement was selected.",
      { exact: true },
    ),
  ).toBeVisible();
  await expect(page.getByLabel(/^API key\s*\*?$/)).toHaveCount(0);
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Close", exact: true })
    .filter({ hasText: "Close" })
    .click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("status")).toHaveText("Selected: ");
  expect(registrations).toBe(1);
  expect(reads).toBe(1);
  expect(calls.filter((value) => value === "requestResult")).toHaveLength(0);
});

for (const status of [404, 503]) {
  test(`registered Device followed by detail ${status} remains saved and returns without another exchange`, async ({
    page,
  }) => {
    const calls = await mockFlow(page, false);
    await page.route("**/api/trpc/authentications.get", async (route) => {
      await route.fulfill({
        status,
        json: {
          error: {
            json: {
              message: "Unavailable",
              code: status === 404 ? -32004 : -32603,
              data: {
                code: status === 404 ? "NOT_FOUND" : "INTERNAL_SERVER_ERROR",
                path: "authentications.get",
                reason: status === 404 ? "DOMAIN_REASON_NOT_FOUND" : null,
                httpStatus: status,
              },
            },
          },
        },
      });
    });
    await start(page);
    await page.clock.runFor(5000);
    await expect(
      page.getByText(
        "The connection was saved, but could not be loaded for selection. No replacement was selected.",
        { exact: true },
      ),
    ).toBeVisible();
    await page
      .getByRole("dialog")
      .getByRole("button", { name: "Close", exact: true })
      .filter({ hasText: "Close" })
      .click();
    await page.clock.resume();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByRole("status")).toHaveText("Selected: ");
    expect(calls.filter((value) => value === "startDevice")).toHaveLength(1);
    expect(calls.filter((value) => value === "pollDevice")).toHaveLength(1);
    expect(calls.filter((value) => value === "requestResult")).toHaveLength(0);
    expect(calls.filter((value) => value === "deviceStatus")).toHaveLength(0);
  });
}
