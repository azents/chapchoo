import { expect, test } from "@playwright/test";

test.use({ colorScheme: "dark" });

test("the built desktop entry point displays the greeting with its packaged theme", async ({
  page,
}) => {
  await page.goto("/");
  const heading = page.getByRole("heading", {
    name: "Hello, world!",
    level: 1,
  });
  await expect(heading).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute(
    "data-mantine-color-scheme",
    "dark",
  );
  const loadedFontFaces = await page.evaluate(async () => {
    return (await document.fonts.load('400 1rem "Pretendard"', "Hello, world!"))
      .length;
  });
  expect(loadedFontFaces).toBeGreaterThan(0);
});
