import { expect, test } from "@playwright/test";

test("grant inventory preserves focus and action visibility across desktop widths", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 800 });
  await page.goto(
    "/iframe.html?id=admin-grant-inventory--inventory&viewMode=story",
  );
  const action = page
    .getByRole("row", { name: /new@example\.invalid/ })
    .getByRole("button");
  await action.scrollIntoViewIfNeeded();
  await action.focus();
  await expect(action).toBeInViewport({ ratio: 1 });
  await page.setViewportSize({ width: 1440, height: 800 });
  await expect(action).toBeFocused();
  await expect(action).toBeInViewport({ ratio: 1 });
  await expect(action).toBeEnabled();
});
