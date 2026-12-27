import { expect, test } from "@playwright/test";

for (const width of [390, 1180]) {
  test(`browse tasks from the activity sheet at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(
      "/iframe.html?id=chat-conversation--activity-tasks&viewMode=story",
    );
    const dialog = page.getByRole("dialog");
    await expect(dialog.locator("[data-task-id]:visible")).toHaveCount(2);
    await dialog.getByRole("button", { name: /전체 보기/ }).click();
    await expect(dialog.locator("[data-task-id]:visible")).toHaveCount(5);
    await dialog.getByRole("button", { name: /완료한 작업/ }).click();
    await expect(dialog.locator("[data-task-id]:visible")).toHaveCount(7);
    await dialog.getByRole("button", { name: /도쿄 출장 준비/ }).click();
    await expect(
      dialog.getByText("여행자 보험", { exact: true }),
    ).toBeVisible();
    await expect(dialog.getByText("남은 준비물 알림")).toBeVisible();
    const checks = dialog.getByRole("checkbox");
    await expect(checks).toHaveCount(4);
    await expect(checks.first()).toBeDisabled();
    await expect(checks.first()).toBeChecked();
    await expect(dialog.getByText(/여권과 항공권은/)).toHaveCount(0);
    await dialog.getByRole("button", { name: /인수인계/ }).click();
    await expect(dialog.getByText(/여권과 항공권은/)).toBeVisible();
    expect(
      await dialog.evaluate((el) => el.scrollWidth - el.clientWidth),
    ).toBeLessThanOrEqual(1);
    await dialog.getByRole("button", { name: "뒤로" }).click();
    await expect(dialog.locator("[data-task-id]:visible")).toHaveCount(7);
  });
}
