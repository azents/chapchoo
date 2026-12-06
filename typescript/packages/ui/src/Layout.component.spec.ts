import { chromium, expect, test } from "@playwright/test";

test("balanced geometry responds to width without changing typesetting", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1023, height: 900 });
  await page.goto(
    "/iframe.html?id=shared-ui-applicationshell--loaded&viewMode=story",
  );
  const header = page.getByRole("banner");
  const sidebar = page.locator("aside");
  const row = sidebar.getByRole("button", { name: "Password resets" });
  const reading = page.getByRole("cell", { name: "member@example.com" });
  await expect(row).toBeVisible();
  const fontSize = await reading.evaluate(
    (node) => getComputedStyle(node).fontSize,
  );
  await expect(header).toHaveCSS("min-height", "76px");
  await expect(sidebar).toHaveCSS("width", "258px");
  await expect(row).toHaveCSS("min-height", "44px");
  await page.setViewportSize({ width: 1024, height: 900 });
  await expect(header).toHaveCSS("min-height", "56px");
  await expect(sidebar).toHaveCSS("width", "224px");
  await expect(row).toHaveCSS("min-height", "40px");
  await expect(reading).toHaveCSS("font-size", fontSize);
  await expect(reading).toHaveCSS("padding-top", "6px");
  await row.focus();
  await expect(row).toBeFocused();
  await page.setViewportSize({ width: 1023, height: 900 });
  await expect(row).toBeFocused();
  await expect(row).toHaveCSS("min-height", "44px");
});

test("a wide touch viewport preserves the non-balanced control and shell sizes", async ({
  browser,
  baseURL,
}) => {
  const page = await browser.newPage({
    baseURL,
    viewport: { width: 1440, height: 900 },
    hasTouch: true,
  });
  try {
    await page.goto(
      "/iframe.html?id=shared-ui-applicationshell--loaded&viewMode=story",
    );
    await expect(page.getByRole("banner")).toHaveCSS("min-height", "76px");
    await expect(page.locator("aside")).toHaveCSS("width", "258px");
    await page.goto(
      "/iframe.html?id=shared-ui-fields--control-sizes&viewMode=story",
    );
    const pair = page
      .locator('[data-control-size="sm"] [data-control-pair]')
      .first();
    await expect(pair.getByRole("textbox")).toHaveCSS("min-height", "44px");
    await expect(pair.getByRole("button")).toHaveCSS("min-height", "44px");
  } finally {
    await page.close();
  }
});

test("a secondary coarse pointer keeps the larger shell and control frames", async ({
  baseURL,
}) => {
  const browser = await chromium.launch({
    args: [
      "--blink-settings=availablePointerTypes=6,primaryPointerType=4,availableHoverTypes=3,primaryHoverType=2",
    ],
  });
  try {
    const page = await browser.newPage({
      baseURL,
      viewport: { width: 1440, height: 900 },
    });
    await page.goto(
      "/iframe.html?id=shared-ui-applicationshell--empty&viewMode=story",
    );
    expect(
      await page.evaluate(
        () =>
          matchMedia(
            "(pointer: fine) and (hover: hover) and (any-pointer: coarse)",
          ).matches,
      ),
    ).toBe(true);
    await expect(page.getByRole("banner")).toHaveCSS("min-height", "76px");
    await expect(
      page.getByRole("button", { name: "Issue signup grant" }),
    ).toHaveCSS("min-height", "44px");
  } finally {
    await browser.close();
  }
});

for (const width of [1280, 390]) {
  test(`shared form sizes align at ${width}px and preserve enlarged text`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    for (const story of [
      "control-sizes",
      "disabled-control-sizes",
      "invalid-control-sizes",
    ]) {
      await page.goto(
        `/iframe.html?id=shared-ui-fields--${story}&viewMode=story`,
      );
      await expect(page.locator("[data-control-pair]")).toHaveCount(35);
      const defaultPair = page
        .locator('[data-control-size="sm"] [data-control-pair]')
        .first();
      await expect(defaultPair.getByRole("textbox")).toHaveCSS(
        "min-height",
        width === 1280 ? "40px" : "44px",
      );
      await expect(defaultPair.getByRole("button")).toHaveCSS(
        "min-height",
        width === 1280 ? "40px" : "44px",
      );
      if (width === 1280 && story === "control-sizes") {
        const compact = page.getByRole("button", { name: "Compact action" });
        const bounds = await compact.boundingBox();
        expect(bounds?.height).toBeGreaterThanOrEqual(32);
        expect(bounds?.width).toBeGreaterThanOrEqual(32);
      }
      for (const scale of ["100%", "200%"]) {
        await page.evaluate((value) => {
          document.documentElement.style.fontSize = value;
        }, scale);
        for (const pair of await page.locator("[data-control-pair]").all()) {
          const frame = pair.locator(".mantine-Input-input").first();
          const button = pair.locator(".mantine-Button-root");
          const inputBox = await frame.boundingBox();
          const buttonBox = await button.boundingBox();
          expect(inputBox).not.toBeNull();
          expect(buttonBox).not.toBeNull();
          // Multi-value controls may wrap when text enlarges or space narrows.
          if (
            width === 390 &&
            (await pair.locator(".mantine-MultiSelect-root").count())
          ) {
            expect(inputBox?.height ?? 0).toBeGreaterThanOrEqual(
              (buttonBox?.height ?? 0) - 1,
            );
          } else {
            expect(
              Math.abs((inputBox?.height ?? 0) - (buttonBox?.height ?? 0)),
            ).toBeLessThanOrEqual(1);
          }
          if (width === 390) {
            const editor = pair
              .locator('input:not([type="hidden"]),select')
              .first();
            if (await editor.count()) {
              expect(
                await editor.evaluate((element) =>
                  parseFloat(getComputedStyle(element).fontSize),
                ),
              ).toBeGreaterThanOrEqual(16);
            }
          }
        }
        expect(
          await page
            .getByRole("textbox", { name: "Multiline" })
            .evaluate((element) => element.getBoundingClientRect().height),
        ).toBeGreaterThan(44);
      }
    }
  });
}

test("desktop sidebar and workspace scroll independently, including short windows", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 700 });
  await page.goto(
    "/iframe.html?id=shared-ui-applicationshell--long-content&viewMode=story",
  );
  const sidebar = page.locator("aside");
  const footer = sidebar.locator("nav a, nav button").last();
  const workspace = page.getByRole("main").locator("..");
  await expect(footer).toBeVisible();
  const initial = await footer.boundingBox();
  await workspace.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  expect(
    await workspace.evaluate((element) => element.scrollTop),
  ).toBeGreaterThan(0);
  expect(await footer.boundingBox()).toEqual(initial);
  expect(await sidebar.evaluate((element) => element.scrollTop)).toBe(0);
  expect(
    await page.evaluate(() => document.documentElement.scrollHeight),
  ).toBeLessThanOrEqual(700);

  await page.setViewportSize({ width: 1280, height: 300 });
  await page.goto(
    "/iframe.html?id=shared-ui-applicationshell--long-navigation&viewMode=story",
  );
  await expect(sidebar.getByRole("link")).toHaveCount(20);
  expect(
    await sidebar.evaluate(
      (element) => element.scrollHeight > element.clientHeight,
    ),
  ).toBe(true);
  await sidebar.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  expect(
    await sidebar.evaluate((element) => element.scrollTop),
  ).toBeGreaterThan(0);
  const bounds = await sidebar.boundingBox();
  const bottom = await footer.boundingBox();
  expect(bottom?.y).toBeGreaterThanOrEqual(bounds?.y ?? 0);
  // Native scrollHeight/scrollTop round to whole pixels while line boxes retain
  // fractional CSS pixels. Reject meaningful clipping without a rounding false positive.
  expect((bottom?.y ?? 0) + (bottom?.height ?? 0) - 300).toBeLessThan(1);
  expect(await workspace.evaluate((element) => element.scrollTop)).toBe(0);

  await page.setViewportSize({ width: 390, height: 700 });
  await page.goto(
    "/iframe.html?id=shared-ui-applicationshell--long-content&viewMode=story",
  );
  await expect(sidebar).toHaveCSS("overflow-y", "visible");
  expect(
    await page.evaluate(() => document.documentElement.scrollHeight),
  ).toBeGreaterThan(700);
});
