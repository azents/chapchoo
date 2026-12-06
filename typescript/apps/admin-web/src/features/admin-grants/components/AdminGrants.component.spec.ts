import { expect, test } from "@playwright/test";

test("grant inventory shares desktop density without clipping its actions", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 800 });
  await page.goto(
    "/iframe.html?id=admin-grant-inventory--inventory&viewMode=story",
  );
  const email = page.getByRole("textbox");
  const table = page.getByRole("table");
  const action = table.getByRole("button").first();
  await expect(email).toHaveCSS("min-height", "44px");
  await expect(table.getByRole("cell").first()).toHaveCSS(
    "padding-top",
    "12px",
  );
  await page.setViewportSize({ width: 1440, height: 800 });
  await expect(email).toHaveCSS("min-height", "40px");
  await expect(table.getByRole("cell").first()).toHaveCSS("padding-top", "6px");
  await expect(action).toBeInViewport();
  await action.focus();
  await expect(action).toBeFocused();
  expect((await action.boundingBox())?.height).toBeGreaterThanOrEqual(32);
});
