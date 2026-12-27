import { expect, test } from "@playwright/test";

test.use({
  hasTouch: true,
  isMobile: true,
  viewport: { width: 390, height: 844 },
});

test("a tap on the background ends editing without affecting field interactions", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=shared-ui-fields--editable-controls&viewMode=story",
  );
  const search = page.getByRole("searchbox", { name: "Search" });
  await search.tap();
  await expect(search).toBeFocused();
  await search.tap();
  await expect(search).toBeFocused();
  const message = page.getByRole("textbox", { name: "Message", exact: true });
  await message.tap();
  await expect(message).toBeFocused();

  // Reproduce a browser keeping focus on a non-focusable background.
  await page.evaluate(() => {
    document.body.addEventListener("mousedown", (event) =>
      event.preventDefault(),
    );
  });
  await page.touchscreen.tap(4, 140);
  await expect(message).not.toBeFocused();
  await expect(message).toHaveValue("A short note.");
  const note = page.getByRole("textbox", { name: "Plain text note" });
  await note.focus();
  await page.mouse.click(4, 140);
  await expect(note).toBeFocused();
  const caption = page.getByText("Use 8–64 characters", { exact: false });
  await caption.evaluate((element) => element.setAttribute("tabindex", "-1"));
  await caption.tap();
  await expect(note).not.toBeFocused();
});
