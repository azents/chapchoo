import { computerCopy } from "@chapchoo/web-core/computer-messages";
import { expect, test } from "@playwright/test";

test("Chat shares the desktop rail and leaves its editor and status usable", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1023, height: 800 });
  await page.goto(
    "/iframe.html?id=chat-conversation--density-study&viewMode=story",
  );
  const sidebar = page.locator("#chat-sidebar");
  const status = page.locator("[data-activity-indicator]");
  const editor = page.getByRole("textbox", { name: "메시지", exact: true });
  await expect(sidebar).toHaveCSS("width", "258px");
  await expect(editor).toHaveCSS("font-size", "16px");
  await page.setViewportSize({ width: 1440, height: 800 });
  await expect(sidebar).toHaveCSS("width", "224px");
  await expect(editor).toHaveCSS("font-size", "16px");
  await expect(status).toBeInViewport();
  await editor.fill("다음 일정도 알려줘.");
  await expect(
    page.getByRole("button", { name: "보내기", exact: true }),
  ).toBeEnabled();
});

test("underfilled Chat loads successive pages without losing bottom follow", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 1800 });
  await page.goto(
    "/iframe.html?id=chat-conversation--underfilled-pagination&viewMode=story",
  );
  const log = page.getByRole("log", { name: "Message", exact: true });
  await expect(
    page.locator('[id="message-receipt-assistant%3Apage-20"]'),
  ).toBeAttached();
  await expect
    .poll(() =>
      log.evaluate(
        (element) =>
          element.scrollHeight - element.scrollTop - element.clientHeight,
      ),
    )
    .toBeLessThan(2);
  await page
    .getByRole("button", { name: "Receive message", exact: true })
    .click();
  await expect(
    page.getByText(/Unread message/, { exact: false }),
  ).toBeAttached();
  await expect
    .poll(() =>
      log.evaluate(
        (element) =>
          element.scrollHeight - element.scrollTop - element.clientHeight,
      ),
    )
    .toBeLessThan(2);
});

for (const width of [390, 1280]) {
  test(`Chat overlays hand off one glass backdrop at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(
      "/iframe.html?id=chat-conversation--activity-supply-07-navigation&viewMode=story",
    );
    const activity = page.getByRole("dialog", {
      name: "작업 상태",
      exact: true,
    });
    const model = activity.getByRole("button", { name: /모델.*Terra/ });
    const backdrops = page.locator(
      ".mantine-Drawer-overlay:visible, .mantine-Modal-overlay:visible",
    );
    const verifyGlass = async () => {
      await expect(backdrops).toHaveCount(1);
      await expect(backdrops).toHaveCSS("backdrop-filter", "blur(4px)");
    };
    await verifyGlass();
    await model.click();
    const popup = page.getByRole("dialog", { name: "모델 변경", exact: true });
    await expect(popup).toBeVisible();
    await expect(
      popup.getByRole("button", { name: "취소", exact: true }),
    ).toBeFocused();
    for (const key of ["Tab", "Shift+Tab"]) {
      await page.keyboard.press(key);
      expect(
        await popup.evaluate((node) => node.contains(document.activeElement)),
      ).toBe(true);
    }
    await expect(
      popup.getByRole("radio", { name: "GPT-6.1 Terra" }),
    ).toBeChecked();
    await verifyGlass();
    await page.keyboard.press("Escape");
    await expect(model).toBeFocused();
    await verifyGlass();
    await activity
      .getByRole("button", { name: "전체 기록", exact: true })
      .click();
    const history = page.getByRole("dialog", {
      name: "전체 기록",
      exact: true,
    });
    await expect(history.getByRole("log")).toBeVisible();
    await expect(history).toHaveCSS("border-top-width", "0px");
    await expect(history).toHaveCSS("backdrop-filter", "blur(4px)");
    await verifyGlass();
    await history.getByRole("button", { name: "닫기", exact: true }).click();
    await expect(history).toBeHidden();
    await expect(activity).toBeVisible();
    await verifyGlass();
  });

  test(`Activity puts Computer controls above model settings at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    for (const [state, action] of [
      ["running", "중지"],
      ["stopped", "시작"],
    ]) {
      await page.goto(
        `/iframe.html?id=chat-conversation--activity-computer-${state}&viewMode=story`,
      );
      const activity = page.getByRole("dialog", {
        name: "작업 상태",
        exact: true,
      });
      const detail = activity.getByRole("link", { name: /에이전트 상세/ });
      const power = activity.getByRole("button", { name: action, exact: true });
      const model = activity.getByRole("button", { name: /모델.*Terra/ });
      const permission = activity.getByRole("button", { name: /권한 모드/ });
      const supply = activity.getByRole("button", {
        name: "Codex 실행 설정",
        exact: true,
      });
      const systemPrompt = activity.getByRole("button", {
        name: "시스템 프롬프트",
        exact: true,
      });
      await expect(power).toBeInViewport();
      await expect(power).toBeEnabled();
      // The settings group owns the outline; individual entry buttons are flat.
      for (const entry of [model, permission, supply, systemPrompt]) {
        await expect(entry).toHaveCSS("border-top-width", "0px");
        await expect(entry).toHaveCSS("border-top-left-radius", "0px");
        await expect(entry).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
      }
      await model.focus();
      await expect(model).toHaveCSS("outline-style", "solid");
      await page.keyboard.press("Tab");
      await expect(permission).toBeFocused();
      await expect(permission).toHaveCSS("outline-style", "solid");
      const layout = [detail, power, model, permission, supply, systemPrompt];
      let bottom = 0;
      for (const item of layout) {
        const box = await item.boundingBox();
        if (!box) {
          throw new Error(
            "Expected Activity sections to have a rendered layout",
          );
        }
        expect(box.y).toBeGreaterThanOrEqual(bottom);
        bottom = box.y + box.height;
      }
      const url = page.url();
      const viewport = activity.locator("[data-sheet-viewport]");
      await viewport.evaluate((node) => {
        node.scrollTop = 50;
      });
      const position = await viewport.evaluate((node) => node.scrollTop);
      await supply.focus();
      await page.keyboard.press("Enter");
      const settings = page.getByRole("dialog", {
        name: /Codex 실행 설정/,
      });
      await expect(page.getByRole("dialog")).toHaveCount(1);
      const back = settings.getByRole("button", { name: "뒤로", exact: true });
      await expect(back).toBeFocused();
      await expect(
        settings.getByRole("radio", { name: "자동 준비" }),
      ).toBeChecked();
      await back.click();
      await expect(supply).toBeFocused();
      expect(await viewport.evaluate((node) => node.scrollTop)).toBe(position);
      await systemPrompt.click();
      const prompt = page.getByRole("dialog", { name: /시스템 프롬프트/ });
      await expect(prompt.getByText("이 대화에 적용됨")).toBeVisible();
      await expect(prompt.getByRole("textbox")).toHaveCount(0);
      await prompt.getByRole("button", { name: "뒤로", exact: true }).click();
      await expect(systemPrompt).toBeFocused();
      await expect(page).toHaveURL(url);
    }
  });

  test(`Agent portrait opens Activity and keeps details inside the sheet at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/iframe.html?id=chat-conversation--idle&viewMode=story");
    const profile = page.getByRole("button", {
      name: "작업 상태: 코기",
      exact: true,
    });
    await profile.click();
    const activity = page.getByRole("dialog", {
      name: "작업 상태",
      exact: true,
    });
    await expect(activity).toBeVisible();
    await expect(
      activity.getByRole("link", { name: "코기 에이전트 상세", exact: true }),
    ).toHaveAttribute("href", "/teams/my/agents/corgi");
    await activity.getByRole("button", { name: "닫기", exact: true }).click();
    await expect(activity).toBeHidden();
    await profile.focus();
    await profile.press("Enter");
    await expect(activity).toBeVisible();
  });
}

test("Activity model and permissions rows stay flat and clearly disabled after a read error", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(
    "/iframe.html?id=chat-conversation--activity-model-read-failed&viewMode=story",
  );
  const activity = page.getByRole("dialog", { name: "작업 상태", exact: true });
  const model = activity.getByRole("button", { name: /모델.*Terra/ });
  const permission = activity.getByRole("button", { name: /권한 모드/ });
  const supply = activity.getByRole("button", { name: "Codex 실행 설정" });
  const enabledColor = await supply.evaluate(
    (node) => getComputedStyle(node).color,
  );
  for (const entry of [model, permission]) {
    await expect(entry).toBeDisabled();
    await expect(entry).not.toHaveCSS("color", enabledColor);
    await expect(entry).toHaveCSS("border-top-width", "0px");
  }
  const alerts = activity.getByRole("alert");
  await expect(
    alerts.filter({ hasText: "모델 선택지를 불러올 수 없습니다." }),
  ).toBeVisible();
  await expect(
    alerts.filter({ hasText: "권한 모드를 불러오지 못했습니다." }),
  ).toBeVisible();
  await alerts.getByRole("button", { name: "새로고침", exact: true }).click();
  await expect(alerts).toHaveCount(0);
  for (const entry of [model, permission]) {
    await expect(entry).toBeEnabled();
    await expect(entry).toHaveCSS("color", enabledColor);
  }
});

test("flat Activity Settings buttons retain their borderless hit area", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--activity-model-read-failed&viewMode=story",
  );
  const activity = page.getByRole("dialog", { name: "작업 상태", exact: true });
  const supply = activity.getByRole("button", { name: "Codex 실행 설정" });
  await supply.hover();
  const box = await supply.boundingBox();
  if (!box) {
    throw new Error("Expected a visible settings button");
  }
  const x = Math.floor(box.x + box.width / 2);
  const y = Math.ceil(box.y + box.height);
  const hitsOutside = (): Promise<boolean> =>
    supply.evaluate(
      (element, point) =>
        element.contains(document.elementFromPoint(point.x, point.y)),
      { x, y },
    );
  expect(await hitsOutside()).toBe(false);
  await page.mouse.down();
  await expect(supply).toHaveCSS("translate", "0px 1px");
  expect(await hitsOutside()).toBe(false);
  await page.mouse.move(x, y);
  await page.mouse.up();
  await expect(supply).toBeVisible();
});

test("the Activity Indicator press composes with its running pulse and opens on release", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(
    "/iframe.html?id=chat-conversation--indicator-motion&viewMode=story",
  );
  const chip = page.locator("[data-activity-indicator]");
  const status = chip.getByRole("button");
  await page.getByRole("button", { name: "Toggle fixture activity" }).click();
  await expect(status).toContainText("생각 중");
  const before = await chip.evaluate(async (node) => {
    const pulse = node.getAnimations().find((a) => a instanceof CSSAnimation);
    if (!pulse) {
      throw new Error("Missing work pulse");
    }
    pulse.pause();
    await pulse.ready;
    pulse.currentTime = 280 + 0.13 * 4400;
    const style = getComputedStyle(node);
    return { scale: style.transform, shadow: style.boxShadow };
  });
  expect(before.scale).not.toBe("none");
  const box = await status.boundingBox();
  if (!box) {
    throw new Error("Expected status target geometry");
  }
  await page.mouse.move(box.x + box.width / 2, Math.ceil(box.y));
  await page.mouse.down();
  await expect(chip).toHaveCSS("translate", "0px 1px");
  await expect(chip).toHaveCSS("transform", before.scale);
  await expect(chip).toHaveCSS("box-shadow", before.shadow);
  await expect(status).toHaveCSS(
    "-webkit-tap-highlight-color",
    "rgba(0, 0, 0, 0)",
  );
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.mouse.up();
  await expect(page.getByRole("dialog", { name: "작업 상태" })).toBeVisible();
  await expect(chip).toHaveCSS("translate", "none");
});

test("Activity Indicator changes size immediately with reduced motion", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(
    "/iframe.html?id=chat-conversation--indicator-motion&viewMode=story",
  );
  const chip = page.locator("[data-activity-indicator]");
  await expect(chip.getByRole("button")).toHaveText("코기");
  await expect(chip).toHaveAttribute("style", /width:/);
  const previous = await chip.getAttribute("style");
  await page.getByRole("button", { name: "Toggle fixture activity" }).click();
  await expect(chip.getByRole("button")).toContainText("생각 중");
  await expect.poll(() => chip.getAttribute("style")).not.toBe(previous);
  await expect(chip).toHaveCSS("transition-duration", "0s");
  await expect(chip).toHaveCSS("animation-name", "none");
  await expect(chip).toHaveCSS("transform", "none");
});

test("Activity Indicator pulses only during current work", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--indicator-motion&viewMode=story",
  );
  const chip = page.locator("[data-activity-indicator]");
  const toggle = page.getByRole("button", { name: "Toggle fixture activity" });
  const wait = page.getByRole("button", { name: "Toggle fixture input wait" });
  const baseShadow = await chip.evaluate(
    (node) => getComputedStyle(node).boxShadow,
  );
  await expect(chip).toHaveCSS("animation-name", "none");
  await toggle.click();
  await expect(chip.getByRole("button")).toContainText("생각 중");
  await expect(chip).toHaveCSS("animation-duration", "4.4s");
  await expect
    .poll(() =>
      chip.evaluate((node) =>
        node
          .getAnimations()
          .some((animation) => animation instanceof CSSAnimation),
      ),
    )
    .toBe(true);

  await wait.click();
  await expect(chip.getByRole("button")).not.toContainText("생각 중");
  await expect(chip).toHaveCSS("animation-name", "none");
  await expect(chip).toHaveCSS("box-shadow", baseShadow);
  await wait.click();
  await expect(chip).toHaveCSS("animation-duration", "4.4s");
  await toggle.click();
  await expect(chip.getByRole("button")).toHaveText("코기");
  await expect(chip).toHaveCSS("animation-name", "none");
});

for (const width of [390, 1280]) {
  test(`Activity Indicator fits its current content after Start at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    const chip = page.locator("[data-activity-indicator]");
    await page.goto(
      "/iframe.html?id=chat-conversation--start-transition&viewMode=story",
    );
    const start = chip.getByRole("button", { name: "시작", exact: true });
    await expect(start).toBeVisible();
    const stoppedHeight = await chip.evaluate((node) => node.clientHeight);

    await start.click();
    await expect(start).toHaveCount(0);
    const status = chip.getByRole("button");
    await expect(status).toContainText("시작 중");
    await expect
      .poll(() =>
        status.evaluate((button) => {
          const body = button.parentElement;
          const frame = button.closest("[data-activity-indicator]");
          if (!body || !frame) {
            throw new Error(
              "Expected the Activity Indicator around the status",
            );
          }
          const padding = getComputedStyle(body);
          const { width, height } = button.getBoundingClientRect();
          const contentWidth =
            width +
            parseFloat(padding.paddingLeft) +
            parseFloat(padding.paddingRight);
          const contentHeight =
            height +
            parseFloat(padding.paddingTop) +
            parseFloat(padding.paddingBottom);
          return Math.max(
            Math.abs(frame.clientWidth - contentWidth),
            Math.abs(frame.clientHeight - contentHeight),
          );
        }),
      )
      .toBeLessThan(1);
    expect(await chip.evaluate((node) => node.clientHeight)).toBeLessThan(
      stoppedHeight,
    );
  });

  test(`Activity Indicator stays centered as its label appears and clears at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(
      "/iframe.html?id=chat-conversation--indicator-motion&viewMode=story",
    );
    const chip = page.locator("[data-activity-indicator]");
    const toggle = page.getByRole("button", {
      name: "Toggle fixture activity",
    });
    await expect(chip.getByRole("button")).toHaveText("코기");
    await expect(chip).toHaveAttribute("style", /width:/);
    await chip.getByRole("button").evaluate(async (button) => {
      const style = getComputedStyle(button);
      await document.fonts.load(
        `${style.fontSize} ${style.fontFamily}`,
        "코기 생각 중 컴퓨터 사용 중",
      );
      await document.fonts.ready;
    });
    const transition = () =>
      chip.evaluate(
        (node) =>
          new Promise<{
            start: number;
            middle: number;
            end: number;
            drift: number;
            middleShadow: string;
          }>((resolve, reject) => {
            node.addEventListener("transitionrun", function capture(event) {
              if (
                !(event instanceof TransitionEvent) ||
                event.propertyName !== "width"
              ) {
                return;
              }
              node.removeEventListener("transitionrun", capture);
              const animation = node
                .getAnimations()
                .find(
                  (entry) =>
                    entry instanceof CSSTransition &&
                    entry.transitionProperty === "width",
                );
              if (!animation) {
                reject(new Error("Missing width transition"));
                return;
              }
              animation.pause();
              void animation.ready
                .then(() => {
                  animation.currentTime = 0;
                  const initial = node.getBoundingClientRect();
                  animation.currentTime = 120;
                  const middle = node.getBoundingClientRect();
                  const middleShadow = getComputedStyle(node).boxShadow;
                  animation.finish();
                  const end = node.getBoundingClientRect();
                  resolve({
                    start: initial.width,
                    middle: middle.width,
                    end: end.width,
                    drift: Math.abs(
                      middle.x +
                        middle.width / 2 -
                        initial.x -
                        initial.width / 2,
                    ),
                    middleShadow,
                  });
                })
                .catch(reject);
            });
          }),
      );
    const expand = transition();
    await toggle.click();
    const expanded = await expand;
    expect(expanded.start).toBeLessThan(expanded.middle);
    expect(expanded.middle).toBeLessThan(expanded.end);
    expect(expanded.drift).toBeLessThan(1);
    await expect(chip.getByRole("button")).toContainText("생각 중");
    const shrink = transition();
    await toggle.click();
    const shrunk = await shrink;
    expect(shrunk.start).toBeGreaterThan(shrunk.middle);
    expect(shrunk.middle).toBeGreaterThan(shrunk.end);
    expect(shrunk.drift).toBeLessThan(1);
    await expect(chip.getByRole("button")).toHaveText("코기");

    await toggle.click();
    await expect(chip.getByRole("button")).toContainText("생각 중");
    const heldPulse = await chip.evaluateHandle(async (node) => {
      const pulse = node
        .getAnimations()
        .find((animation) => animation instanceof CSSAnimation);
      if (!pulse) {
        throw new Error("Missing activity pulse");
      }
      pulse.pause();
      await pulse.ready;
      await Promise.all(
        node
          .getAnimations()
          .filter((animation) => animation instanceof CSSTransition)
          .map((animation) => animation.finished),
      );
      return pulse;
    });
    const shadowAt = (phase: number) =>
      chip.evaluate(
        (node, { pulse, phase }) => {
          pulse.currentTime = 280 + phase * 4400;
          return getComputedStyle(node).boxShadow;
        },
        { pulse: heldPulse, phase },
      );
    const restingShadow = await shadowAt(0);
    const glowingShadow = await shadowAt(0.24);
    expect(glowingShadow).not.toBe(restingShadow);
    const workingWidth = await chip.evaluate(
      (node) => getComputedStyle(node).width,
    );
    const progress = page.getByRole("button", {
      name: "Change fixture progress",
    });
    const growing = transition();
    await progress.click();
    const grown = await growing;
    expect(grown.start).toBeLessThan(grown.middle);
    expect(grown.middle).toBeLessThan(grown.end);
    expect(grown.drift).toBeLessThan(1);
    expect(grown.middleShadow).toBe(glowingShadow);
    await expect(chip.getByRole("button")).toContainText("컴퓨터 사용 중");
    expect(
      await chip.evaluate(
        (node, pulse) => node.getAnimations().includes(pulse),
        heldPulse,
      ),
    ).toBe(true);

    await progress.click();
    await expect(chip.getByRole("button")).toContainText("생각 중");
    await expect(chip).toHaveCSS("width", workingWidth);
    await expect(chip).toHaveCSS("box-shadow", glowingShadow);
    expect(
      await chip.evaluate(
        (node, pulse) => node.getAnimations().includes(pulse),
        heldPulse,
      ),
    ).toBe(true);
    await heldPulse.dispose();
  });

  test(`queued message becomes a normal receipt without changing bubble geometry at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(
      "/iframe.html?id=chat-conversation--pending-input&viewMode=story",
    );
    const message = page
      .locator('[data-kind="user"]')
      .filter({ hasText: "두 저장소의 작업 현황을 정리해줘." });
    await expect(message).toHaveCount(1);
    await page.evaluate(async () => {
      await document.fonts.load(
        "14px Pretendard",
        "두 저장소의 작업 현황을 정리해줘.",
      );
      await document.fonts.ready;
    });
    const measurements: { width: number; height: number }[] = [];
    for (const inserted of [false, true]) {
      if (inserted) {
        await page
          .getByRole("button", { name: "Record pending input", exact: true })
          .click();
      }
      await expect(message).toHaveCount(1);
      await expect(message.locator("[data-user-bubble]")).toHaveCSS(
        "opacity",
        inserted ? "1" : "0.6",
      );
      measurements.push(
        await message.locator('[class*="userBubble"]').evaluate((bubble) => {
          const bounds = bubble.getBoundingClientRect();
          return { width: bounds.width, height: bounds.height };
        }),
      );
      await expect(message.getByRole("status")).toHaveCount(0);
    }
    expect(measurements[0]).toEqual(measurements[1]);
  });

  test(`retained activity is withdrawn during observation refresh at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(
      "/iframe.html?id=chat-conversation--status-refreshing&viewMode=story",
    );
    const status = page.getByRole("button", { name: /코기.*작업 상태/ });
    await expect(status).toBeVisible();
    await expect(status.getByLabel("대화 불러오는 중…")).toBeVisible();
    await expect(status.getByText("생각 중", { exact: true })).toHaveCount(0);
    await expect(status.getByText("작업 중", { exact: true })).toHaveCount(0);
    await expect(page.getByText("확인되지 않음", { exact: true })).toHaveCount(
      0,
    );
    await expect(page.getByText("상태 확인 중", { exact: true })).toHaveCount(
      0,
    );
    await expect(
      page.getByRole("textbox", { name: "메시지", exact: true }),
    ).toBeEnabled();
  });
}

for (const width of [390, 1280]) {
  test(`composer keeps Codex and Send at its original right edge at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(
      "/iframe.html?id=chat-conversation--composer-empty&viewMode=story",
    );
    const input = page.getByRole("textbox", { name: "Message", exact: true });
    const send = page.getByRole("button", { name: "Send", exact: true });
    await expect(input).toBeEnabled();
    await expect(send).toBeDisabled();
    await input.fill("Keep the existing composer");
    await expect(send).toBeEnabled();
    await expect
      .poll(() =>
        send.evaluate((button) => {
          const composer = button.closest("footer");
          const label = button.previousElementSibling;
          if (!composer || !label) {
            return false;
          }
          const bounds = composer.getBoundingClientRect();
          const sendBounds = button.getBoundingClientRect();
          const labelBounds = label.getBoundingClientRect();
          return (
            label.textContent === "Codex" &&
            labelBounds.left > bounds.left + bounds.width / 2 &&
            labelBounds.right <= sendBounds.left &&
            sendBounds.right <= bounds.right
          );
        }),
      )
      .toBe(true);
  });
}

for (const width of [390, 1280]) {
  test(`activity exposes Agent details and opens its separate full history at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(
      "/iframe.html?id=chat-conversation--no-plan-activity&viewMode=story",
    );
    await page.getByRole("button", { name: /코기.*작업 상태/ }).click();
    const activity = page.getByRole("dialog", {
      name: "작업 상태",
      exact: true,
    });
    const details = activity.getByRole("link", {
      name: "코기 에이전트 상세",
      exact: true,
    });
    await expect(details).toBeVisible();
    await expect(details).toHaveAttribute("href", "/teams/my/agents/corgi");
    await expect
      .poll(() =>
        activity.evaluate(
          (element) => element.scrollWidth <= element.clientWidth,
        ),
      )
      .toBe(true);
    await details.focus();
    await expect(details).toBeFocused();
    await activity
      .getByRole("button", { name: "전체 기록", exact: true })
      .click();
    await expect(
      page.getByRole("dialog", { name: "전체 기록", exact: true }),
    ).toBeVisible();
  });
}

for (const story of [
  "sending-with-active-work",
  "reader-error-with-active-work",
]) {
  test(`current-work Stop remains available independently of the composer/read state: ${story}`, async ({
    page,
  }) => {
    await page.goto(
      `/iframe.html?id=chat-conversation--${story}&viewMode=story`,
    );
    const input = page.getByRole("textbox", { name: "Message", exact: true });
    await expect(input).toBeEnabled();
    if (story === "reader-error-with-active-work") {
      await expect(page.getByRole("log").getByRole("alert")).toHaveCount(0);
      await expect(page.locator("[data-activity-indicator]")).toContainText(
        "Conversation could not be updated",
      );
      await input.fill("Recorded history is unavailable, but I can write.");
      await expect(
        page.getByRole("button", { name: "Send", exact: true }),
      ).toBeEnabled();
    }
    await page.getByRole("button", { name: /Corgi.*Activity/ }).click();
    const activity = page.getByRole("dialog", {
      name: "Activity",
      exact: true,
    });
    const stop = activity.getByRole("button", {
      name: "Stop work",
      exact: true,
    });
    await expect(stop).toBeEnabled();
    await stop.click();
    await expect(activity.getByRole("status")).toHaveText("Cancellation sent");
  });
}

test("a native text plan uses its typed text instead of empty generic content", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--text-plan&viewMode=story",
  );
  await page.getByRole("button", { name: /Corgi.*Activity/ }).click();
  await expect(
    page.getByRole("dialog", { name: "Activity", exact: true }),
  ).toContainText("First, inspect the current implementation.");
});

test("selected history entry keeps focus after the activity sheet exits", async ({
  page,
}) => {
  await page.goto("/iframe.html?id=chat-conversation--english&viewMode=story");
  await page.getByRole("button", { name: /Corgi.*Activity/ }).click();
  const activity = page.getByRole("dialog", { name: "Activity", exact: true });
  await activity
    .getByRole("button", { name: /I am checking the opening hours/ })
    .click();
  const history = page.getByRole("dialog", {
    name: "Full history",
    exact: true,
  });
  await expect(history).toBeVisible();
  await expect(activity).toBeHidden();
  await expect(
    page.locator('[id="history-assistant%3Aassistant-two"]'),
  ).toBeFocused();
});

test("full history keeps focus inside its dialog after the activity sheet exits", async ({
  page,
}) => {
  await page.goto("/iframe.html?id=chat-conversation--english&viewMode=story");
  await page.getByRole("button", { name: /Corgi.*Activity/ }).click();
  const activity = page.getByRole("dialog", { name: "Activity", exact: true });
  await activity
    .getByRole("button", { name: "Full history", exact: true })
    .click();
  const history = page.getByRole("dialog", {
    name: "Full history",
    exact: true,
  });
  await expect(activity).toBeHidden();
  await expect
    .poll(() =>
      history.evaluate((dialog) => dialog.contains(document.activeElement)),
    )
    .toBe(true);
});

test("nested Computer dialogs retain activity and return focus on Escape", async ({
  page,
}) => {
  await page.goto("/iframe.html?id=chat-conversation--english&viewMode=story");
  await page.getByRole("button", { name: /Corgi.*Activity/ }).click();
  const activity = page.getByRole("dialog", { name: "Activity", exact: true });
  const stop = activity.getByRole("button", { name: "Stop", exact: true });
  await stop.click();
  await expect(
    page.getByRole("dialog", { name: "Stop", exact: true }),
  ).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(activity).toBeVisible();
  await expect(stop).toBeFocused();
  const details = activity.getByRole("button", {
    name: "Computer details",
    exact: true,
  });
  await details.click();
  await expect(
    page.getByRole("dialog", { name: "Computer details", exact: true }),
  ).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(activity).toBeVisible();
  await expect(details).toBeFocused();
  await activity.getByRole("button", { name: "Close", exact: true }).click();
  await expect(
    page.getByRole("button", { name: /Corgi.*Activity/ }),
  ).toBeFocused();
});

test("failed Start is visible without opening activity", async ({ page }) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--failed-start&viewMode=story",
  );
  await expect(page.getByRole("alert")).toHaveText(
    /컴퓨터 시작 요청 오류.*연결 오류/,
  );
  await expect(
    page.getByRole("button", { name: /코기.*작업 상태/ }),
  ).not.toContainText(computerCopy("ko-KR").lostSubmission);
});

test("measured input and overlay clearance honor enlarged root text", async ({
  page,
}) => {
  await page.goto("/iframe.html?id=chat-conversation--english&viewMode=story");
  await page.evaluate(() => {
    document.documentElement.style.fontSize = "200%";
  });
  const input = page.getByRole("textbox", { name: "Message", exact: true });
  await input.fill("One\nTwo\nThree\nFour\nFive\nSix");
  const metrics = await input.evaluate((element) => {
    const style = getComputedStyle(element);
    return {
      height: Number.parseFloat(style.height),
      line: Number.parseFloat(style.lineHeight),
    };
  });
  expect(metrics.height).toBeLessThanOrEqual(metrics.line * 5 + 1);
  expect(metrics.height).toBeGreaterThanOrEqual(metrics.line * 4);
  const log = page.getByRole("log", { name: "Message", exact: true });
  await expect
    .poll(() =>
      log.evaluate(
        (element) =>
          element.scrollHeight - element.clientHeight - element.scrollTop,
      ),
    )
    .toBeLessThan(2);
  await expect
    .poll(() =>
      page.evaluate(() => {
        const footer = document.querySelector("footer");
        if (!footer) {
          return false;
        }
        const actual = footer.getBoundingClientRect().height;
        const shell = footer.parentElement;
        return shell
          ? Math.abs(
              Number.parseFloat(
                getComputedStyle(shell).getPropertyValue("--composer-space"),
              ) - actual,
            ) < 1
          : false;
      }),
    )
    .toBe(true);
});

for (const trigger of ["Receive message", "Receive question"]) {
  test(`unread content exposes a latest action that acknowledges it: ${trigger}`, async ({
    page,
  }) => {
    await page.goto(
      "/iframe.html?id=chat-conversation--unread-messages&viewMode=story",
    );
    const log = page.getByRole("log", { name: "Message", exact: true });
    await log.hover();
    await page.mouse.wheel(0, 200);
    const input = page.getByRole("textbox", { name: "Message", exact: true });
    await input.fill("One\nTwo\nThree\nFour\nFive");
    await expect
      .poll(() =>
        log.evaluate(
          (element) =>
            element.scrollHeight - element.clientHeight - element.scrollTop,
        ),
      )
      .toBeLessThan(2);
    await page.mouse.move(800, 300);
    await page.mouse.wheel(0, -500);
    await expect
      .poll(() =>
        log.evaluate(
          (element) =>
            element.scrollHeight - element.clientHeight - element.scrollTop,
        ),
      )
      .toBeGreaterThan(200);
    await page.getByRole("button", { name: trigger, exact: true }).click();
    await expect(
      page.getByRole("button", { name: "View new messages", exact: true }),
    ).toBeVisible();
    await page
      .getByRole("button", { name: "View new messages", exact: true })
      .click();
    await expect
      .poll(() =>
        log.evaluate(
          (element) =>
            element.scrollHeight - element.clientHeight - element.scrollTop,
        ),
      )
      .toBeLessThan(2);
  });
}

test("updating an existing reply preserves detached reading without a new-event notification", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--unread-messages&viewMode=story",
  );
  const log = page.getByRole("log", { name: "Message", exact: true });
  await expect
    .poll(() => log.evaluate((element) => element.scrollTop))
    .toBeGreaterThan(0);
  await log.evaluate((element) => {
    element.scrollTop = 100;
  });
  const before = await log.evaluate((element) => element.scrollTop);
  await page
    .getByRole("button", { name: "Update earlier reply", exact: true })
    .click();
  await expect(
    page.getByText("Updated earlier reply.", { exact: false }),
  ).toBeAttached();
  await expect(
    page.getByRole("button", { name: "View new messages", exact: true }),
  ).toHaveCount(0);
  await expect
    .poll(() => log.evaluate((element) => element.scrollTop))
    .toBeCloseTo(before, 0);
});

test("main Chat automatically prepends older messages and retains its reading anchor", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--automatic-pagination&viewMode=story",
  );
  const log = page.getByRole("log", { name: "Message", exact: true });
  await expect
    .poll(() => log.evaluate((element) => element.scrollTop))
    .toBeGreaterThan(0);
  const top = await log.evaluate((element) => {
    element.scrollTop = 0;
    return element
      .querySelector('[id="message-receipt-assistant%3Apage-11"]')
      ?.getBoundingClientRect().top;
  });
  await expect(
    page.locator('[id="message-receipt-assistant%3Apage-1"]'),
  ).toBeAttached();
  await expect
    .poll(() =>
      page
        .locator('[id="message-receipt-assistant%3Apage-11"]')
        .evaluate((element) => element.getBoundingClientRect().top),
    )
    .toBeCloseTo(top ?? 0, 0);
});

for (const width of [320, 390, 1280]) {
  test(`conversation input, activity and Agent navigation at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto(
      "/iframe.html?id=chat-conversation--connected&viewMode=story",
    );
    const main = page.getByRole("main", { name: "코기", exact: true });
    const input = page.getByRole("textbox", { name: "메시지", exact: true });
    await expect(input).toBeEnabled();
    await expect
      .poll(() =>
        page.evaluate(
          () => document.documentElement.scrollWidth <= window.innerWidth,
        ),
      )
      .toBe(true);
    await main.getByRole("button", { name: /코기.*작업 상태/ }).click();
    const activity = page.getByRole("dialog", {
      name: "작업 상태",
      exact: true,
    });
    await expect(activity).toBeVisible();
    await activity
      .getByRole("button", { name: "작업 중지", exact: true })
      .click();
    await expect(
      activity.getByText("취소 요청 전달됨", { exact: true }),
    ).toBeVisible();
    await activity.getByRole("button", { name: "닫기", exact: true }).click();
    await input.fill("첫 번째 메시지");
    await input.press("Enter");
    await expect(
      main.getByText("첫 번째 메시지", { exact: true }),
    ).toBeVisible();
    await input.fill("두 번째 메시지");
    await page.getByRole("button", { name: "보내기", exact: true }).click();
    await expect(
      main.getByText("두 번째 메시지", { exact: true }),
    ).toBeVisible();
    const log = page.getByRole("log", { name: "메시지", exact: true });
    await log.evaluate((element) => {
      element.scrollTop = 0;
    });
    await input.fill(
      "여러 줄\n입력해도\n이전 대화를\n읽는 위치를\n유지합니다\n여섯째 줄",
    );
    await expect
      .poll(() => log.evaluate((element) => element.scrollTop))
      .toBe(0);
    await input.fill("");
    if (width > 768) {
      await main
        .getByRole("button", { name: "사이드바 접기", exact: true })
        .click();
      await main
        .getByRole("button", { name: "사이드바 펼치기", exact: true })
        .click();
    } else {
      await main
        .getByRole("button", { name: "에이전트와 대화", exact: true })
        .click();
    }
    const navigation =
      width > 768
        ? page.locator("#chat-sidebar")
        : page.getByRole("dialog", {
            name: "에이전트와 대화",
            exact: true,
          });
    await expect(
      navigation.getByRole("link", { name: /비숑/ }),
    ).toHaveAttribute("href", "/teams/my/agents/bichon/chat");
    await expect(
      navigation.getByRole("link", { name: "새 에이전트", exact: true }),
    ).toHaveAttribute("href", "/teams/my/new-agent");
  });
}

test("Computer readiness preserves ordinary composition and placeholder", async ({
  page,
}) => {
  for (const state of [
    "stopped",
    "disconnected",
    "unknown",
    "computer-starting",
    "computer-restarting",
  ]) {
    await page.goto(
      `/iframe.html?id=chat-conversation--${state}&viewMode=story`,
    );
    const input = page.getByRole("textbox", { name: "메시지", exact: true });
    await expect(input).toBeEnabled();
    await expect(input).toHaveAttribute("aria-placeholder", /코기 ·/);
    await input.fill("준비 전에도 평소처럼 입력");
    await expect(
      page.getByRole("button", { name: "보내기", exact: true }),
    ).toBeEnabled();
    await expect(page.getByRole("log")).toBeVisible();
  }
});

test("stale Computer information does not lock the retained conversation or composer", async ({
  page,
}) => {
  for (const state of ["stale", "stale-stopped"]) {
    await page.goto(
      `/iframe.html?id=chat-conversation--${state}&viewMode=story`,
    );
    const composer = page.getByRole("textbox", { name: "메시지", exact: true });
    await composer.fill("조회 상태와 별개로 작성");
    await expect(
      page.getByRole("button", { name: "보내기", exact: true }),
    ).toBeEnabled();
    await expect(
      page.getByText("I am checking the opening hours.", { exact: true }),
    ).toBeVisible();
    const main = page.getByRole("main");
    await expect(
      main.getByRole("button", {
        name: computerCopy("ko-KR").retry,
        exact: true,
      }),
    ).toHaveCount(0);
    await expect(
      main.locator("header").getByText("읽기 전용", { exact: true }),
    ).toHaveCount(0);
    await expect(
      main.getByRole("textbox", { name: "메시지", exact: true }),
    ).toHaveAttribute("aria-placeholder", /메시지 보내기/);
    await page.getByRole("button", { name: /코기.*작업 상태/ }).click();
    await expect(
      page.getByRole("dialog", { name: "작업 상태", exact: true }),
    ).toBeVisible();
  }
});

test("confirmed native startup failure is explained without claiming delivery or hiding recovery", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--native-failed&viewMode=story",
  );
  await expect(
    page
      .locator('header button[aria-haspopup="dialog"]')
      .getByText("Codex 실행 실패", { exact: true }),
  ).toBeVisible();
  await expect(
    page
      .getByRole("log")
      .getByRole("button", { name: "전송 실패", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByText("작업 상태를 확인할 수 없음", { exact: true }),
  ).toHaveCount(0);
  await page
    .getByRole("button", { name: /코기.*Codex 실행 실패.*작업 상태/ })
    .click();
  const dialog = page.getByRole("dialog", { name: "작업 상태", exact: true });
  await expect(
    dialog.getByRole("region", { name: "Codex 실행 실패" }),
  ).toContainText(
    "컴퓨터에 설정된 경로에서 Codex 실행 파일을 찾지 못했습니다.",
  );
  await expect(
    dialog.getByRole("button", { name: "전체 기록" }),
  ).toBeAttached();
  await expect(
    dialog.getByRole("link", { name: "코기 에이전트 상세", exact: true }),
  ).toHaveAttribute("href", "/teams/my/agents/corgi");
});
test("authentication requirement has a reachable setup action, not an unexplained disabled composer", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--authentication-required&viewMode=story",
  );
  await expect(
    page
      .locator('header button[aria-haspopup="dialog"]')
      .getByText("Codex 인증 필요", { exact: true }),
  ).toBeVisible();
  const composer = page.getByRole("textbox", { name: "메시지", exact: true });
  await composer.fill("Codex 인증과 별개로 작성");
  await expect(
    page.getByRole("button", { name: "보내기", exact: true }),
  ).toBeEnabled();
  await page
    .getByRole("button", { name: /코기.*Codex 인증 필요.*작업 상태/ })
    .click();
  const dialog = page.getByRole("dialog", { name: "작업 상태", exact: true });
  await expect(
    dialog.getByRole("region", { name: "Codex 인증 필요" }),
  ).toContainText("이 에이전트에 선택된 Codex 인증이 없습니다.");
  await expect(
    dialog.getByRole("link", { name: "Codex 인증 설정", exact: true }),
  ).toHaveAttribute("href", "/teams/my/agents/corgi");
});
test("not-started and preparing conversations never masquerade as execution failure", async ({
  page,
}) => {
  const cases: [string, string][] = [
    ["not-started", "메시지를 보내 대화 시작"],
    ["native-starting", "Codex 실행 중"],
  ];
  for (const [story, label] of cases) {
    await page.goto(
      `/iframe.html?id=chat-conversation--${story}&viewMode=story`,
    );
    await expect(
      page
        .locator('header button[aria-haspopup="dialog"]')
        .getByText(label, { exact: true }),
    ).toBeVisible();
    await expect(
      page.getByText("Codex 실행 실패", { exact: true }),
    ).toHaveCount(0);
  }
});
test("explicit retry replaces a failed queue row and Delete removes it without changing history", async ({
  page,
}) => {
  const story =
    "/iframe.html?id=chat-conversation--queue-delivery-error&viewMode=story";
  await page.goto(story);
  const log = page.getByRole("log");
  const recorded = log.locator("[data-message-id]");
  await expect(recorded).toHaveCount(2);
  await log.getByRole("button", { name: "전송 실패" }).click();
  await page
    .getByRole("menuitem", { name: "다시 보내기", exact: true })
    .click();
  await expect(
    log.locator('[data-input-operation="queue-failed"]'),
  ).toHaveCount(0);
  await expect(
    log.locator('[data-input-operation="queue-requeued"]'),
  ).toHaveCount(1);
  await expect(recorded).toHaveCount(2);
  await page.goto(story);
  await log.getByRole("button", { name: "전송 실패" }).click();
  await page.getByRole("menuitem", { name: "제거", exact: true }).click();
  await expect(log.locator("[data-input-operation]")).toHaveCount(0);
  await expect(recorded).toHaveCount(2);
});
test("auth withdrawal replaces the protected conversation surface", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=chat-conversation--signed-out&viewMode=story",
  );
  await expect(
    page.getByRole("button", { name: "로그인", exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("log")).toHaveCount(0);
});

test("localized status and long identity remain usable on narrow screens", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 844 });
  for (const state of ["english", "japanese", "french"]) {
    await page.goto(
      `/iframe.html?id=chat-conversation--${state}&viewMode=story`,
    );
    await expect(page.getByRole("textbox")).toBeEnabled();
    await expect
      .poll(() =>
        page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      )
      .toBe(true);
    await page
      .locator('header button[aria-haspopup="dialog"]')
      .filter({ has: page.locator("strong") })
      .click();
    await expect(page.getByRole("dialog")).toBeVisible();
    await expect
      .poll(() =>
        page
          .getByRole("dialog")
          .locator('[class*="panelBody"]')
          .evaluate((element) => element.scrollWidth <= element.clientWidth),
      )
      .toBe(true);
  }
});
