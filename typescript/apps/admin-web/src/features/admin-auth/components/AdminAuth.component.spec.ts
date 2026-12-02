import { expect, test } from "@playwright/test";
import messages from "../../../../messages/en-US.json" with { type: "json" };

test("an Admin Mantine button retains its original hit area exactly once on release", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=admin-authentication--password-login&viewMode=story",
  );
  const login = page.getByRole("button", { name: messages.AdminAuth.login });
  await expect(login).toBeVisible();
  // Align the button's original top edge to a device-independent CSS pixel.
  await login.evaluate((element) => {
    const box = element.getBoundingClientRect();
    const topOffset = Math.ceil(box.top) - box.top;
    element.style.marginTop = `${topOffset}px`;
    element.addEventListener("click", (event) => {
      event.preventDefault();
      element.dataset.clicks = String(Number(element.dataset.clicks ?? 0) + 1);
    });
  });
  const box = await login.boundingBox();
  if (!box) {
    throw new Error("Expected a visible login button");
  }
  const x = Math.floor(box.x + box.width / 2);
  const y = Math.round(box.y);
  const hitsButton = (position: number): Promise<boolean> =>
    login.evaluate(
      (element, [left, top]) =>
        element.contains(document.elementFromPoint(left, top)),
      [x, position] as const,
    );
  expect(await hitsButton(y)).toBe(true);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await expect(login).toHaveCSS("translate", "0px 1px");
  expect(await hitsButton(y)).toBe(true);
  expect(await hitsButton(Math.ceil(box.y + box.height))).toBe(false);
  await expect(login).not.toHaveAttribute("data-clicks");
  await page.mouse.up();
  await expect(login).toHaveAttribute("data-clicks", "1");
  await expect(login).toHaveCSS("translate", "none");
});

test("Admin actions retain the shared Mantine press and honor reduced motion", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=admin-authentication--password-login&viewMode=story",
  );
  const login = page.getByRole("button", { name: messages.AdminAuth.login });
  await login.hover();
  await expect(login).toHaveCSS("translate", "none");
  await page.mouse.down();
  await expect(login).toHaveCSS("translate", "0px 1px");
  await page.mouse.move(0, 0);
  await page.mouse.up();
  await expect(login).toHaveCSS("translate", "none");

  await page.emulateMedia({ reducedMotion: "reduce" });
  await login.hover();
  await page.mouse.down();
  await expect(login).toHaveCSS("translate", "none");
  await page.mouse.move(0, 0);
  await page.mouse.up();
});

test("Admin login keeps its server-selected character during form re-renders", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=admin-authentication--server-selected-character&viewMode=story",
  );
  const image = page.locator('img[src$="/06-border-collie-216.webp"]');
  await expect(image).toBeVisible();
  await page.locator('input[type="email"]').fill("typing@example.invalid");
  await page.locator('input[type="password"]').fill("typing-password");
  await expect(page.locator('input[type="email"]')).toHaveValue(
    "typing@example.invalid",
  );
  await expect(image).toBeVisible();
  await expect(page.locator('img[src*="/design-assets/"]')).toHaveCount(1);
});

test("rejected Admin form renders the exact permission guidance", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=admin-authentication--rejected&viewMode=story",
  );
  await expect(page.getByRole("alert")).toHaveText(
    messages.Errors.permissionDenied,
  );
  await expect(
    page.getByRole("button", { name: messages.AdminAuth.login }),
  ).toBeVisible();
});
