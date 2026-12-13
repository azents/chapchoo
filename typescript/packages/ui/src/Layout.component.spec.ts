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
  for (const story of [
    "control-sizes",
    "disabled-control-sizes",
    "invalid-control-sizes",
  ]) {
    test(`shared form ${story} align at ${width}px and preserve enlarged text`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 900 });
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
        // Measure each pair in the same layout pass at this scale.
        const measurements = await page
          .locator("[data-control-pair]")
          .evaluateAll((pairs) =>
            pairs.map((pair) => {
              const input = pair.querySelector(".mantine-Input-input");
              const buttons = pair.querySelectorAll(".mantine-Button-root");
              const editor = pair.querySelector(
                'input:not([type="hidden"]),select',
              );
              if (!input || buttons.length !== 1 || !buttons[0]) {
                throw new Error("Missing or ambiguous form control");
              }
              return {
                field: input.getBoundingClientRect().height,
                button: buttons[0].getBoundingClientRect().height,
                wraps: Boolean(pair.querySelector(".mantine-MultiSelect-root")),
                font: editor
                  ? parseFloat(getComputedStyle(editor).fontSize)
                  : null,
              };
            }),
          );
        expect(measurements).toHaveLength(35);
        for (const { field, button, wraps, font } of measurements) {
          expect(field).toBeGreaterThan(0);
          expect(button).toBeGreaterThan(0);
          if (width === 390 && wraps) {
            expect(field).toBeGreaterThanOrEqual(button - 1);
          } else {
            expect(Math.abs(field - button)).toBeLessThanOrEqual(1);
          }
          if (width === 390 && font !== null) {
            expect(font).toBeGreaterThanOrEqual(16);
          }
        }
        expect(
          await page
            .getByRole("textbox", { name: "Multiline" })
            .evaluate((element) => element.getBoundingClientRect().height),
        ).toBeGreaterThan(44);
      }
    });
  }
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
