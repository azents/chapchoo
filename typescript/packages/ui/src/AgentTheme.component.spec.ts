import { expect, test } from "@playwright/test";

for (const palette of ["rose", "teal"]) {
  test(`Agent ${palette} primary theme reaches portaled dialog controls`, async ({
    page,
  }) => {
    await page.goto(
      `/iframe.html?id=shared-ui-agent-theme--${palette}&viewMode=story`,
    );
    const portal = page.getByRole("button", {
      name: "Portal action",
      exact: true,
    });
    await expect(portal).toBeVisible();
    const swatch = await page.evaluate(
      (key) =>
        getComputedStyle(document.documentElement)
          .getPropertyValue(`--chapchoo-profile-${key}-swatch`)
          .trim(),
      palette,
    );
    const colors = await page.evaluate((color) => {
      const sample = document.createElement("span");
      document.body.append(sample);
      sample.style.color = color;
      const swatchColor = getComputedStyle(sample).color;
      sample.style.color = `color-mix(in srgb, ${color} 17%, transparent)`;
      const glassColor = getComputedStyle(sample).color;
      sample.remove();
      return { swatchColor, glassColor };
    }, swatch);
    await expect(portal).toHaveCSS("background-color", colors.glassColor);
    await expect(
      page.getByRole("button", {
        name: "Agent action",
        exact: true,
        includeHidden: true,
      }),
    ).toHaveCSS("background-color", colors.swatchColor);
  });
}
