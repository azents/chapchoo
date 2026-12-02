import { expect, test } from "@playwright/test";
import messages from "../../../../messages/en-US.json" with { type: "json" };

test("destructive Team confirmations disclose the affected Agents and Computer data", async ({
  page,
}) => {
  for (const [story, warning] of [
    ["leave-confirmation", messages.accounts.leaveAgentWarning],
    ["remove-confirmation", messages.accounts.removeAgentWarning],
    ["delete-pending", messages.accounts.deleteWarning],
  ] as const) {
    await page.goto(
      `/iframe.html?id=accounts-workspace--${story}&viewMode=story`,
    );
    await expect(page.getByRole("dialog")).toContainText(warning);
  }
});

test("login keeps its server-selected character during form re-renders", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=accounts-authentication--server-selected-character&viewMode=story",
  );
  const image = page.locator('img[src$="/05-husky-216.webp"]');
  await expect(image).toBeVisible();
  await page
    .getByRole("textbox", { name: messages.accounts.email })
    .fill("typing@example.invalid");
  await page.locator('input[type="password"]').fill("typing-password");
  await expect(
    page.getByRole("textbox", { name: messages.accounts.email }),
  ).toHaveValue("typing@example.invalid");
  await expect(image).toBeVisible();
  await expect(page.locator('img[src*="/design-assets/"]')).toHaveCount(1);
});

test("the invitations destination presents the received invitations and their actions", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=accounts-workspace--received-invitations&viewMode=story",
  );
  await expect(
    page
      .getByRole("heading", {
        name: messages.accounts.receivedInvitations,
        exact: true,
      })
      .first(),
  ).toBeVisible();
  await expect(
    page.getByRole("main").getByText("Engineering", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: messages.accounts.accept, exact: true }),
  ).toBeVisible();
});

test("reset completion component announces the app-owned exact message", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=accounts-authentication--reset-complete&viewMode=story",
  );
  await expect(page.getByRole("status")).toHaveText(
    messages.accounts.resetDone,
  );
  await expect(
    page.getByRole("link", { name: messages.accounts.backToLogin }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: messages.accounts.savePassword }),
  ).toHaveCount(0);
});

test("owner workspace component fits a 375-wide viewport", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto("/iframe.html?id=accounts-workspace--owner&viewMode=story");
  await expect(
    page.getByRole("heading", { name: "Design team", exact: true }),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        document.documentElement.scrollWidth <=
        document.documentElement.clientWidth,
    ),
  ).toBe(true);
});

for (const reducedMotion of ["no-preference", "reduce"] as const) {
  test(`the Remove member menu keeps its danger background while held (${reducedMotion})`, async ({
    page,
  }) => {
    await page.emulateMedia({ reducedMotion });
    await page.goto("/iframe.html?id=accounts-workspace--owner&viewMode=story");
    await page
      .getByRole("button", { name: messages.accounts.actions, exact: true })
      .first()
      .click();
    const remove = page.getByRole("menuitem", {
      name: messages.accounts.remove,
    });
    await remove.hover();
    const hover = await remove.evaluate(
      (element) => getComputedStyle(element).backgroundColor,
    );
    expect(hover).not.toBe("rgba(0, 0, 0, 0)");
    await page.mouse.down();
    await expect(remove).toHaveCSS("background-color", hover);
    await expect(remove).toHaveCSS(
      "translate",
      reducedMotion === "reduce" ? "none" : "0px 1px",
    );
    await page.mouse.move(0, 0);
    await page.mouse.up();
  });
}

test("auth footer links lead to other modes rather than the current screen", async ({
  page,
}) => {
  for (const [story, current] of [
    ["password-login", "/login"],
    ["request-signup", "/signup"],
    ["administrator-link-required", "/reset-password"],
  ]) {
    await page.goto(
      `/iframe.html?id=accounts-authentication--${story}&viewMode=story`,
    );
    await expect(page.locator("main")).toBeVisible();
    await expect(page.locator(`a[href="${current}"]`)).toHaveCount(0);
    await expect(page.locator("main a")).toHaveCount(2);
  }
});
