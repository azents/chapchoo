import { expect, test } from "@playwright/test";

test("queue pagination exposes retained failures beyond the latest 24 after reload", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 4000 });
  await page.goto(
    "/iframe.html?id=chat-conversation--queue-pages&viewMode=story",
  );
  await expect(page.locator("[data-input-operation]")).toHaveCount(30);
  const oldest = page.locator('[data-input-operation="queue-page-0"]');
  await expect(oldest).toContainText("Queued item 0");
  await oldest.getByRole("button", { name: "전송 실패" }).click();
  for (const name of ["다시 보내기", "제거"]) {
    await expect(page.getByRole("menuitem", { name })).toBeEnabled();
  }
});

for (const width of [390, 1280]) {
  test(`queued and failed bubbles are dimmed without dimming recovery controls/${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    for (const state of ["queue-waiting", "queue-delivery-error"]) {
      await page.goto(
        `/iframe.html?id=chat-conversation--${state}&viewMode=story&globals=locale:ko-KR`,
      );
      const row = page.locator("[data-input-operation]").last();
      await expect(row).toBeVisible();
      await expect(row.locator("[data-user-bubble]")).toHaveCSS(
        "opacity",
        "0.6",
      );
      await expect(row).toHaveCSS("opacity", "1");
      await expect(
        page
          .locator("[data-user-bubble]")
          .filter({ hasText: "안녕, 지금 대화할 수 있어?" })
          .first(),
      ).toHaveCSS("opacity", "1");
      if (state === "queue-waiting") {
        await expect(row.getByRole("alert")).toHaveCount(0);
      } else {
        const failure = row.getByRole("button", { name: "전송 실패" });
        await expect(row.getByRole("alert")).toBeVisible();
        await expect(row.getByRole("button")).toHaveCount(1);
        await expect(failure).toHaveCSS("height", "44px");
        await failure.click();
        const mobile = width === 390;
        const choices = page.getByRole(mobile ? "dialog" : "menu");
        const role = mobile ? "button" : "menuitem";
        const retry = choices.getByRole(role, { name: "다시 보내기" });
        const remove = choices.getByRole(role, { name: "제거" });
        await expect(retry).toBeEnabled();
        await expect(remove).toBeEnabled();
        if (mobile) {
          await expect(choices).toBeInViewport();
          expect((await choices.boundingBox())?.y).toBeGreaterThan(450);
          await expect(remove).toHaveAttribute("data-destructive", "true");
          for (const action of [retry, remove]) {
            await expect(action).toHaveCSS("height", "44px");
          }
          await expect(choices).toContainText(
            "두 저장소의 작업 현황을 정리해줘.",
          );
          await choices.getByRole("button", { name: "닫기" }).click();
        } else {
          await page.keyboard.press("Escape");
        }
        await expect(choices).toBeHidden();
        await expect(failure).toBeVisible();
        await failure.click();
        await retry.click();
        await expect(
          page.locator('[data-input-operation="queue-failed"]'),
        ).toHaveCount(0);
        await expect(
          page.locator(
            '[data-input-operation="queue-requeued"] [data-user-bubble]',
          ),
        ).toHaveCSS("opacity", "0.6");
      }
    }
  });

  test(`enqueue failure retains the composer draft without a pending bubble/${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.goto(
      "/iframe.html?id=chat-conversation--composer-request-error&viewMode=story&globals=locale:ko-KR",
    );
    await expect(
      page.getByRole("textbox", { name: "메시지", exact: true }),
    ).toHaveText("두 저장소의 작업 현황을 정리해줘.");
    await expect(page.getByRole("alert")).toContainText("연결 오류");
    await expect(page.locator("[data-input-operation]")).toHaveCount(0);
  });
}
