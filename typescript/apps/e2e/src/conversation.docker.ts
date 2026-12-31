import { test, expect } from "@playwright/test";
import type { Page } from "@playwright/test";
import { Assembly } from "@chapchoo/testenv/assembly";
import { nativeConversation } from "@chapchoo/testenv/nativeConversation";

async function savePrompt(page: Page, content: string): Promise<void> {
  await page
    .getByRole("button", { name: "Edit system prompt", exact: true })
    .click();
  const editor = page.getByRole("dialog", {
    name: "System prompt",
    exact: true,
  });
  await editor
    .getByRole("textbox", { name: "Instructions", exact: true })
    .fill(content);
  await editor.getByRole("button", { name: "Save", exact: true }).click();
  await expect(editor).toHaveCount(0);
}

function recordConversationBody(started: number | null): void {
  if (started === null) return;
  test.info().annotations.push({
    type: "conversation-body-ms",
    description: String(Math.round(performance.now() - started)),
  });
}

async function installVoiceMediaFixture(page: Page): Promise<void> {
  // Simulate only negotiated media; the scenario uses real browser RPCs.
  await page.evaluate(() => {
    const stream = new AudioContext().createMediaStreamDestination().stream;
    const [track] = stream.getAudioTracks();
    if (!track) throw new Error("Missing media fixture track");
    const audioTrack: MediaStreamTrack = track;
    document.body.dataset.fixtureTrack = audioTrack.readyState;
    Object.defineProperty(navigator.mediaDevices, "getUserMedia", {
      value: () => Promise.resolve(stream),
    });
    class FixturePeer extends EventTarget {
      iceGatheringState = "complete";
      connectionState = "connected";
      localDescription = { sdp: "fixture-offer" };
      sender = { replaceTrack: () => Promise.resolve() };
      ontrack?: (event: {
        track: MediaStreamTrack;
        transceiver: ReturnType<FixturePeer["getTransceivers"]>[number];
      }) => void;
      addTrack() {
        return this.sender;
      }
      createDataChannel() {
        return {};
      }
      createOffer() {
        return Promise.resolve(this.localDescription);
      }
      setLocalDescription() {
        return Promise.resolve();
      }
      setRemoteDescription() {
        this.ontrack?.({
          track: audioTrack,
          transceiver: { sender: this.sender, currentDirection: "sendrecv" },
        });
        return Promise.resolve();
      }
      getTransceivers() {
        return [{ sender: this.sender, currentDirection: "sendrecv" }];
      }
      close() {
        this.connectionState = "closed";
        document.body.dataset.fixturePeer = "closed";
        document.body.dataset.fixtureTrack = audioTrack.readyState;
      }
    }
    Object.defineProperty(window, "RTCPeerConnection", { value: FixturePeer });
    Object.defineProperty(HTMLMediaElement.prototype, "play", {
      value: () => Promise.resolve(),
    });
  });
}

// Explicit disposable Docker prerequisites are required; no real model is used.
test("owner follows Conversation Work and inspects native typed-answer records", async ({
  browser,
}) => {
  test.setTimeout(660_000);
  const assembly = await test.step("assembly", () =>
    Assembly.createDockerBrowser());
  let fixture: Awaited<ReturnType<typeof nativeConversation>> | null = null;
  const context = await browser.newContext({
    locale: "en-US",
    timezoneId: "UTC",
  });
  let stage = "prerequisite";
  let failure: Error | null = null;
  const page = await context.newPage();
  let messageReads = 0;
  let historyReads = 0;
  let sendRequests = 0;
  let sendStatus = 0;
  let bodyStarted: number | null = null;
  context.on("request", (request) => {
    if (request.url().includes("conversations.send")) sendRequests++;
    if (request.url().includes("conversations.region")) historyReads++;
  });
  page.on("response", (response) => {
    if (response.url().includes("conversations.messages")) messageReads++;
    if (response.url().includes("conversations.send"))
      sendStatus = response.status();
  });
  try {
    fixture = await test.step("native-fixture", () =>
      nativeConversation(assembly));
    stage = "prestart-before-first-send";
    await test.step("capture-ready", () =>
      expect
        .poll(
          async () => {
            const current = await fixture?.current();
            const target = current?.startup?.sessionReady;
            return Boolean(
              target &&
              current?.conversation?.snapshotId === target.snapshotId &&
              current.conversation.nativeSessionId === target.nativeSessionId,
            );
          },
          { timeout: 180_000 },
        )
        .toBe(true));
    bodyStarted = performance.now();
    const prestarted = await fixture.current();
    const prestartTarget = prestarted.startup?.sessionReady;
    expect(prestartTarget).toBeDefined();
    stage = "login";
    await page.goto(`${assembly.generalUrl}/login`);
    await page
      .getByRole("textbox", { name: /^(Email address|Email)$/ })
      .fill(assembly.administrator.email);
    await page
      .getByLabel(/^Password\s*\*?$/)
      .fill(assembly.administrator.password);
    await page.getByRole("button", { name: /^(Log in|Sign in)$/ }).click();
    await expect(
      page.getByRole("heading", { name: "Agents", exact: true }),
    ).toBeVisible();
    stage = "open-chat";
    await page.goto(`${assembly.generalUrl}${fixture.chatPath}`);
    const message = page.getByRole("textbox", { name: "Message", exact: true });
    const log = page.getByRole("log", { name: "Message", exact: true });
    await expect(message).toBeEnabled({ timeout: 90_000 });
    expect(historyReads).toBe(0);
    stage = "open-model-settings";
    await page.getByRole("button", { name: /^Activity: / }).click();
    const settings = page.getByRole("dialog", {
      name: "Activity",
      exact: true,
    });
    stage = "open-advertised-model-picker";
    await settings
      .getByRole("button", { name: /^Model/ })
      .click({ timeout: 45_000 });
    stage = "choose-alternate-model";
    const picker = page.getByRole("dialog", {
      name: "Change model",
      exact: true,
    });
    await expect(
      picker.getByRole("radio", { name: "Fast", exact: true }),
    ).toHaveCount(0);
    await picker.getByText("Alternate fixture model", { exact: true }).click();
    await expect(
      picker.getByRole("radio", {
        name: "Alternate fixture model",
        exact: true,
      }),
    ).toBeChecked();
    stage = "choose-reasoning-effort";
    await picker.getByText("High", { exact: true }).click();
    await expect(
      picker.getByRole("radio", { name: "High", exact: true }),
    ).toBeChecked();
    stage = "choose-speed";
    await picker.getByText("Fast", { exact: true }).click();
    await expect(
      picker.getByRole("radio", { name: "Fast", exact: true }),
    ).toBeChecked();
    stage = "save-alternate-model";
    await picker.getByRole("button", { name: "Save", exact: true }).click();
    await expect(
      settings.getByRole("button", { name: /^Model/ }),
    ).toContainText("Alternate fixture model");
    stage = "choose-native-permissions";
    const permissionEntry = settings.getByRole("button", {
      name: /^Permissions/,
    });
    await expect(permissionEntry).toHaveText("Permissions");
    await permissionEntry.click();
    const permissions = page.getByRole("dialog", {
      name: "Change permissions",
    });
    await expect(permissions.getByRole("radio", { checked: true })).toHaveCount(
      0,
    );
    stage = "select-manual-permissions";
    await permissions.getByText("Ask for approval", { exact: true }).click();
    await expect(
      permissions.getByRole("radio", { name: "Ask for approval", exact: true }),
    ).toBeChecked();
    stage = "save-native-permissions";
    await permissions
      .getByRole("button", { name: "Save", exact: true })
      .click();
    await expect(permissionEntry).toContainText("Ask for approval");
    await page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
    expect(sendRequests).toBe(0);
    // The Activity sheet also owns the existing recent-activity read. The
    // following transcript-only activity must not fetch additional history.
    const historyReadsAfterDetails = historyReads;
    const summary = page.getByRole("region", {
      name: "Current work",
      exact: true,
    });
    await expect(summary).toHaveCount(0);
    const releaseWork = await fixture.holdWork();
    stage = "intentional-publication";
    const inputText =
      "Exercise the deterministic native conversation with a selected model";
    await message.fill(inputText);
    const inputStart = performance.now();
    await page.getByRole("button", { name: "Send", exact: true }).click();
    await expect(
      log.getByText("Intentional fixture publication.", { exact: true }),
    ).toBeVisible({ timeout: 180_000 });
    await expect(log.locator("[data-message-id]")).toHaveCount(2);
    await expect(log.getByText(inputText, { exact: true })).toHaveCount(1);
    await expect(log.locator("[data-message-id]").first()).toContainText(
      inputText,
    );
    await expect(log.locator("[data-message-id]").last()).toContainText(
      "Intentional fixture publication.",
    );
    await expect(
      log.getByText("First assistant output", { exact: true }),
    ).toHaveCount(0);
    const inputToPublicationMs = Math.round(performance.now() - inputStart);
    stage = "verify-first-publication-target-and-work";
    const afterInput = await fixture.current();
    expect(afterInput.conversation?.conversationId).toBe(
      prestarted.conversation?.conversationId,
    );
    expect(afterInput.observedNative?.target).toEqual(prestartTarget);
    const workId = afterInput.work?.id;
    expect(workId).toBeTruthy();
    await expect(
      summary.getByText("Review conversation fixture", { exact: true }),
    ).toBeVisible();
    await expect(summary.getByText("0/2", { exact: true })).toBeVisible();
    const workToggle = summary.getByRole("button", {
      name: "Review conversation fixture 0/2",
      exact: true,
    });
    const anchored = await message.boundingBox();
    await workToggle.click();
    await expect(summary.getByRole("listitem")).toHaveCount(2);
    expect((await message.boundingBox())?.y).toBeCloseTo(anchored?.y ?? -1, 0);
    const initialPage = await context.newPage();
    try {
      const initial = await initialPage.goto(
        `${assembly.generalUrl}${fixture.chatPath}`,
      );
      const html = await initial?.text();
      expect(
        await initialPage.evaluate((source) => {
          const document = new DOMParser().parseFromString(
            source ?? "",
            "text/html",
          );
          return document.querySelector('section[aria-label="Current work"]')
            ?.textContent;
        }, html),
      ).toContain("Review conversation fixture");
    } finally {
      await initialPage.close();
    }
    expect(historyReads).toBe(historyReadsAfterDetails);
    stage = "running-feedback";
    await expect(
      log.getByRole("status").filter({ hasText: "Thinking" }),
    ).toBeVisible();
    await releaseWork();
    stage = "inline-native-answer";
    await expect(
      page.getByRole("heading", {
        name: "Review the native fixture choices",
        exact: true,
      }),
    ).toBeVisible();
    await expect(
      log.getByRole("status").filter({ hasText: "Thinking" }),
    ).toHaveCount(0);
    stage = "save-prompt-during-existing-work";
    const settingsPage = await context.newPage();
    await settingsPage.goto(
      `${assembly.generalUrl}${fixture.chatPath.replace(/\/chat$/, "")}`,
    );
    await savePrompt(settingsPage, "PROJECT_BETA");
    const activeFixture = fixture;
    const expectAppliedPrompt = async (content: string): Promise<void> => {
      await expect
        .poll(
          async () => {
            const current = await activeFixture.current();
            if (current.startup?.failed !== void 0) {
              throw new Error(
                "Native fixture configuration preparation failed",
              );
            }
            const evidence = (await activeFixture.systemPrompt()).prompt;
            return (
              evidence !== undefined &&
              evidence.appliedAt !== void 0 &&
              evidence.sources.some((source) => source.text === content)
            );
          },
          { timeout: 90_000 },
        )
        .toBe(true);
    };
    // An owner edit preserves the ready target while the question is open.
    // Queued input uses that target too, so submit the BETA-specific request
    // only after idle reconciliation has applied BETA.
    expect((await activeFixture.current()).startup?.sessionReady).toEqual(
      prestartTarget,
    );
    await expect(message).toBeEnabled();
    await expect(
      page.getByRole("heading", {
        name: "Review the native fixture choices",
        exact: true,
      }),
    ).toBeVisible();
    stage = "answer-existing-question";
    await page.getByRole("radio", { name: "Stable", exact: true }).check();
    await page
      .getByRole("textbox", { name: "Confirmation note", exact: true })
      .fill("typed native answer");
    stage = "complete-original-question";
    await page
      .getByRole("button", { name: "Send answers", exact: true })
      .click();
    stage = "await-work-handoff";
    await expect(
      log.getByText("Continue with the saved project instructions?", {
        exact: true,
      }),
    ).toBeVisible();
    const handoff = await activeFixture.current();
    expect(handoff.work?.id).toBe(workId);
    expect(handoff.work?.waitingForInput).toBe(true);
    stage = "apply-saved-prompt-when-idle";
    await expectAppliedPrompt("PROJECT_BETA");
    stage = "send-after-prompt-refresh";
    const refreshInput = "Continue after refreshing project instructions";
    await message.fill(refreshInput);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    stage = "await-refreshed-publication";
    await expect(
      log.getByText("Refreshed project fixture publication.", { exact: true }),
    ).toBeVisible({ timeout: 180_000 });
    await expect(log.getByText(refreshInput, { exact: true })).toHaveCount(1);
    expect(sendRequests).toBe(2);
    await expect.poll(() => activeFixture.pendingInputs()).toBe(0);
    const refreshed = await fixture.current();
    expect(refreshed.conversation?.nativeSessionId).toBe(
      prestartTarget?.nativeSessionId,
    );
    expect(refreshed.conversation?.snapshotId).toBe(prestartTarget?.snapshotId);
    await expect(
      page.getByRole("heading", {
        name: "Review the native fixture choices",
        exact: true,
      }),
    ).toHaveCount(0);
    stage = "automatic-continuation-and-work-question";
    await expect(
      log.getByText("Which fixture channel should I use?", { exact: true }),
    ).toBeVisible({ timeout: 180_000 });
    await expect(log.locator("[data-message-id]")).toHaveCount(6);
    const continuationMarker = "[System-generated input]";
    await expect(log.getByText(continuationMarker)).toHaveCount(0);
    await expect(
      summary.getByText("Check revised conversation fixture", { exact: true }),
    ).toBeVisible();
    await expect(summary.getByText("1/2", { exact: true })).toBeVisible();
    await expect(summary.getByRole("button")).toHaveAccessibleName(
      /Check revised conversation fixture.*1\/2/,
    );
    const waiting = await fixture.current();
    expect(waiting.work?.id).toBe(workId);
    expect(waiting.work?.waitingForInput).toBe(true);
    stage = "work-reply-and-finish";
    await message.fill("Use the stable fixture channel");
    await page.getByRole("button", { name: "Send", exact: true }).click();
    await expect(
      log.getByText("Fixture work finished on stable.", { exact: true }),
    ).toBeVisible({ timeout: 180_000 });
    await expect(log.locator("[data-message-id]")).toHaveCount(8);
    await expect(summary).toHaveCount(0);
    await expect(
      log.getByText(/First assistant output|Second assistant utterance/),
    ).toHaveCount(0);
    stage = "latest-system-prompt-sheet";
    const chatUrl = page.url();
    await page
      .getByRole("button", { name: /^Conversation fixture.*Activity$/ })
      .click();
    const activitySheet = page.getByRole("dialog", {
      name: "Activity",
      exact: true,
    });
    const promptEntry = activitySheet.getByRole("button", {
      name: "System prompt",
      exact: true,
    });
    await promptEntry.click();
    const promptSheet = page.getByRole("dialog", {
      name: /System prompt$/,
    });
    const backToActivity = promptSheet.getByRole("button", {
      name: "Back",
      exact: true,
    });
    await expect(page).toHaveURL(chatUrl);
    const ownerSource = promptSheet.getByRole("region", {
      name: "Owner system prompt",
      exact: true,
    });
    await expect(ownerSource.locator("pre")).toHaveText("PROJECT_BETA");
    await savePrompt(settingsPage, "PROJECT_GAMMA");
    await expectAppliedPrompt("PROJECT_GAMMA");
    await backToActivity.click();
    await promptEntry.click();
    await expect(ownerSource.locator("pre")).toHaveText("PROJECT_GAMMA", {
      timeout: 90_000,
    });
    await backToActivity.click();
    await expect(page).toHaveURL(chatUrl);
    stage = "actual-full-records";
    await activitySheet
      .getByRole("button", { name: "Full history", exact: true })
      .click();
    const history = page.getByRole("log", {
      name: "Full history",
      exact: true,
    });
    const continuation = history
      .locator('[data-kind="user"]')
      .filter({ hasText: continuationMarker });
    await expect(continuation).toHaveCount(1);
    await continuation.getByRole("button", { expanded: false }).click();
    await expect(
      continuation.locator("p").filter({ hasText: continuationMarker }),
    ).toHaveText(`${continuationMarker} kind: continuation`);
    await expect(
      continuation.locator("p").filter({
        hasText:
          "Continue active goals using the current authoritative goal context.",
      }),
    ).toContainText("Check revised conversation fixture");
    await expect(
      history.locator('[data-record-origin="publication"]'),
    ).toHaveCount(5);
    const publication = history
      .locator('[data-record-origin="publication"]')
      .first();
    await publication.getByRole("button", { expanded: false }).first().click();
    await expect(
      publication
        .locator("p")
        .filter({ hasText: /^Intentional fixture publication\.$/ }),
    ).toBeVisible();
    await expect(
      publication.getByText("Message accepted.", { exact: true }),
    ).toBeVisible();
    await publication
      .getByRole("button", { name: "Message input and result", exact: true })
      .click();
    await publication
      .locator("summary")
      .filter({ hasText: "Tool input" })
      .click();
    await expect(
      publication.locator("pre").filter({ hasText: /"tool"\s*:\s*"send"/ }),
    ).toBeVisible();
    const outputs = history.locator('[data-record-origin="assistant"]');
    await expect(outputs).toHaveCount(2);
    await outputs
      .first()
      .getByRole("button", { expanded: false })
      .first()
      .click();
    await expect(
      outputs
        .first()
        .locator("p")
        .filter({
          hasText:
            /^First assistant output — updated after the typed answer\.$/,
        }),
    ).toBeVisible();
    await outputs
      .last()
      .getByRole("button", { expanded: false })
      .first()
      .click();
    await expect(
      outputs
        .last()
        .locator("p")
        .filter({
          hasText:
            /^Second assistant utterance: the native fixture received the exact typed answers\.$/,
        }),
    ).toBeVisible();
    const request = history.locator('[data-record-origin="request"]');
    await request.getByRole("button", { expanded: false }).first().click();
    await expect(
      history.getByText("typed native answer", { exact: true }),
    ).toBeVisible();
    await expect(
      history.getByRole("radio", { name: /Stable.*Selected/i }),
    ).toBeChecked();
    await page
      .getByRole("dialog", { name: "Full history", exact: true })
      .getByRole("button", { name: "Close", exact: true })
      .click();
    stage = "saved-versus-applied";
    await page
      .getByRole("button", { name: "Codex setup", exact: true })
      .click();
    const setup = page.getByRole("region", {
      name: "Codex setup",
      exact: true,
    });
    await expect(
      setup.getByRole("radio", {
        name: "Existing Codex installation",
        exact: true,
      }),
    ).toBeChecked();
    await expect(
      setup.getByText("/opt/chapchoo/codex-fixture", { exact: true }),
    ).toHaveCount(2);
    await setup
      .getByRole("radio", { name: "Managed preparation", exact: true })
      .check();
    await setup
      .getByRole("button", { name: "Save selection", exact: true })
      .click();
    await expect(
      setup.getByText("Selection saved", { exact: true }),
    ).toBeVisible();
    await expect(
      setup.getByText("/opt/chapchoo/codex-fixture", { exact: true }),
    ).toHaveCount(1);
    await expect(setup.getByRole("alert")).toContainText(
      "not on the next message",
    );
    await page
      .getByRole("dialog", { name: /Codex setup$/ })
      .getByRole("button", { name: "Close", exact: true })
      .click();
    stage = "reconnect";
    const reread = page.waitForResponse((response) =>
      response.url().includes("conversations.messages"),
    );
    await page.evaluate(() => window.dispatchEvent(new Event("online")));
    await reread;
    stage = "reentry-and-ssr";
    await page.goto(`${assembly.generalUrl}/teams/my/agents`);
    const response = await page.goto(
      `${assembly.generalUrl}${fixture.chatPath}`,
    );
    expect(response).not.toBeNull();
    const html = await response?.text();
    const rendered = await page.evaluate((source) => {
      const document = new DOMParser().parseFromString(
        source ?? "",
        "text/html",
      );
      return [...document.querySelectorAll("article[data-message-id]")].map(
        (element) => element.textContent,
      );
    }, html);
    expect(rendered).toHaveLength(8);
    expect(
      rendered.some((text) =>
        text?.includes("Intentional fixture publication."),
      ),
    ).toBe(true);
    expect(rendered.some((text) => text?.includes(inputText))).toBe(true);
    await expect(log.locator("[data-message-id]")).toHaveCount(8);
    await expect(
      log.getByText(/First assistant output|Second assistant utterance/),
    ).toHaveCount(0);
    stage = "implicit-reply-after-normal-ending";
    const implicitInput = `${continuationMarker}\nExercise a reply without a work plan`;
    const implicitReply = "Fixture replied without a work plan.";
    const releaseImplicitTurn = await fixture.holdWork();
    await message.fill(implicitInput);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    await expect(log.getByText(implicitInput, { exact: true })).toBeVisible({
      timeout: 180_000,
    });
    await expect(summary).toHaveCount(0);
    expect((await fixture.current()).work).toBeUndefined();
    await expect(log.locator("[data-message-id]")).toHaveCount(9);
    const computing = page.getByRole("button", {
      name: / · Using computer · Activity$/,
    });
    await expect(computing).toBeVisible();
    await releaseImplicitTurn();
    await expect(log.getByText(implicitReply, { exact: true })).toBeVisible({
      timeout: 180_000,
    });
    await expect(summary).toHaveCount(0);
    await expect(computing).toHaveCount(0);
    await expect(log.locator("[data-message-id]")).toHaveCount(10);
    await expect(log.getByText(continuationMarker)).toHaveCount(1);
    const evidence = test.info();
    evidence.annotations.push({
      type: "conversation-read-evidence",
      description: `inputToPublicationMs=${inputToPublicationMs};messageReads=${messageReads};historyReads=${historyReads};ssrReceipts=${rendered.length}`,
    });
    stage = "agent-hangup-and-caption-retention";
    await installVoiceMediaFixture(page);
    const previousSends = sendRequests;
    const previousPending = await fixture.pendingInputs();
    await page
      .getByRole("button", { name: "Start voice conversation", exact: true })
      .click();
    const speech = log.locator("[data-voice-caption]");
    await expect(speech).toHaveCount(4);
    await expect(speech.nth(0)).toHaveAttribute("data-kind", "user");
    await expect(speech.nth(0)).toContainText("Hello from the voice fixture.");
    await expect(speech.nth(1)).toHaveAttribute("data-kind", "agent");
    await expect(speech.nth(1)).toContainText("Hello. I can hear you.");
    await expect(speech.nth(2)).toHaveAttribute("data-kind", "user");
    await expect(speech.nth(2)).toContainText("Can we keep this voice note?");
    await expect(speech.nth(3)).toHaveAttribute("data-kind", "agent");
    await expect(speech.nth(3)).toContainText("Yes, the **interrupted** reply");
    const retainedIds = await speech.evaluateAll((entries) =>
      entries.map((entry) => entry.getAttribute("data-message-id")),
    );
    const body = page.locator("body");
    await expect(body).toHaveAttribute("data-fixture-track", "live");
    await fixture.requestFixtureHangup();
    await expect(body).toHaveAttribute("data-fixture-peer", "closed");
    await expect(body).toHaveAttribute("data-fixture-track", "ended");
    await expect(message).toBeEnabled();
    await expect(
      page.getByRole("button", {
        name: "Start voice conversation",
        exact: true,
      }),
    ).toBeEnabled();
    await expect(log.locator("[data-message-id]")).toHaveCount(14);
    expect((await fixture.current()).work).toBeUndefined();
    await page.close();
    const reopened = await context.newPage();
    await reopened.goto(chatUrl);
    const savedSpeech = reopened
      .getByRole("log", { name: "Message", exact: true })
      .locator("[data-voice-caption]");
    await expect(savedSpeech).toHaveCount(4);
    expect(
      await savedSpeech.evaluateAll((entries) =>
        entries.map((entry) => entry.getAttribute("data-message-id")),
      ),
    ).toEqual(retainedIds);
    await expect(savedSpeech.nth(3)).toContainText(
      "Yes, the **interrupted** reply",
    );
    await reopened.reload();
    await expect(savedSpeech).toHaveCount(4);
    await expect(
      reopened.getByRole("textbox", { name: "Message", exact: true }),
    ).toBeEnabled();
    expect(sendRequests).toBe(previousSends);
    expect(await fixture.pendingInputs()).toBe(previousPending);
    recordConversationBody(bodyStarted);
  } catch (error) {
    recordConversationBody(bodyStarted);
    // Only selected numeric facts cross the private fixture boundary.
    let diagnostic = "unavailable";
    try {
      diagnostic = (await fixture?.diagnostics()) ?? "unavailable";
    } catch {
      // Diagnostic failure never replaces the original product failure.
    }
    const locator =
      error instanceof Error
        ? error.message.split("\n").find((line) => line.startsWith("Locator:"))
        : undefined;
    failure = new Error(
      `Native conversation browser failed at ${stage};sendRequests=${sendRequests};sendStatus=${sendStatus};messageReads=${messageReads};historyReads=${historyReads};${diagnostic}${locator ? ` (${locator})` : ""}`,
      { cause: error },
    );
  } finally {
    const cleanup: unknown[] = [];
    for (const close of [
      () => test.step("browser-context-close", () => context.close()),
      () => test.step("native-fixture-close", async () => fixture?.close()),
      () => test.step("assembly-close", () => assembly.close()),
    ]) {
      try {
        await close();
      } catch (error) {
        cleanup.push(error);
      }
    }
    if (cleanup.length)
      throw new AggregateError(
        [...(failure ? [failure] : []), ...cleanup],
        "Conversation acceptance cleanup was unconfirmed",
      );
  }
  if (failure) throw failure;
});

async function finishFixtureQuestion(
  page: Page,
  setStep: (step: string) => void,
): Promise<void> {
  const question = page.getByRole("heading", {
    name: "Review the native fixture choices",
    exact: true,
  });
  setStep("question-visible");
  await expect(question).toBeVisible();
  setStep("choose-answer");
  await page.getByRole("radio", { name: "Stable", exact: true }).check();
  setStep("fill-answer");
  await page
    .getByRole("textbox", { name: "Confirmation note", exact: true })
    .fill("typed native answer");
  setStep("submit-answer");
  await page.getByRole("button", { name: "Send answers", exact: true }).click();
  setStep("question-closed");
  await expect(question).toHaveCount(0);
}

// Restored work scope deliberately cannot prove the empty inventory needed for
// project refresh. Verify deferred Send without changing that separate contract.
test("a stopped Cloud Computer restores its source and delivers an ordinary message once", async ({
  browser,
}) => {
  test.setTimeout(660_000);
  const assembly = await test.step("assembly", () =>
    Assembly.createDockerBrowser());
  let fixture: Awaited<ReturnType<typeof nativeConversation>> | null = null;
  const context = await browser.newContext({
    locale: "en-US",
    timezoneId: "UTC",
  });
  const page = await context.newPage();
  let stage = "prerequisite";
  let failure: Error | null = null;
  let sends = 0;
  let activityReads = 0;
  let answers = 0;
  let answerStatus = 0;
  let bodyStarted: number | null = null;
  const replacementPackage = process.env.CHAPCHOO_E2E_NEXT_PACKAGE_ROOT;
  const replacementImage = process.env.CHAPCHOO_E2E_NEXT_DOCKER_IMAGE;
  page.on("request", (request) => {
    if (request.url().includes("conversations.send")) sends++;
    if (request.url().includes("conversations.answer")) answers++;
  });
  page.on("response", (response) => {
    if (response.url().includes("conversations.activity")) activityReads++;
    if (response.url().includes("conversations.answer"))
      answerStatus = response.status();
  });
  try {
    if (Boolean(replacementPackage) !== Boolean(replacementImage)) {
      throw new Error("Cutover requires both a replacement package and image");
    }
    fixture = await test.step("native-fixture", () =>
      nativeConversation(assembly));
    stage = "initial-source";
    await test.step("capture-ready", () =>
      expect
        .poll(
          async () => {
            const current = await fixture?.current();
            return Boolean(
              current?.startup?.sessionReady &&
              current.conversation?.snapshotId ===
                current.startup.sessionReady.snapshotId &&
              current.conversation.nativeSessionId ===
                current.startup.sessionReady.nativeSessionId,
            );
          },
          { timeout: 180_000 },
        )
        .toBe(true));
    bodyStarted = performance.now();
    const before = await fixture.current();
    const target = before.startup?.sessionReady;
    expect(target).toBeDefined();
    stage = "login";
    await page.goto(`${assembly.generalUrl}/login`);
    await page
      .getByRole("textbox", { name: /^(Email address|Email)$/ })
      .fill(assembly.administrator.email);
    await page
      .getByLabel(/^Password\s*\*?$/)
      .fill(assembly.administrator.password);
    await page.getByRole("button", { name: /^(Log in|Sign in)$/ }).click();
    await expect(
      page.getByRole("heading", { name: "Agents", exact: true }),
    ).toBeVisible();
    await page.goto(`${assembly.generalUrl}${fixture.chatPath}`);
    const message = page.getByRole("textbox", { name: "Message", exact: true });
    const log = page.getByRole("log", { name: "Message", exact: true });
    const text = "Exercise the deterministic native conversation";
    const publication = log.getByText("Intentional fixture publication.", {
      exact: true,
    });
    const rows = log.locator("[data-message-id]");
    const docker = assembly.docker;
    const originalExecution = replacementPackage
      ? await docker?.current()
      : null;
    let originalRows: (string | null)[] = [];
    if (replacementPackage && replacementImage) {
      stage = "seed-previous-product-history";
      if (!docker || !originalExecution)
        throw new Error("Previous execution was not verified");
      await docker.writeMarker(originalExecution);
      await message.fill(text);
      await page.getByRole("button", { name: "Send", exact: true }).click();
      await expect(publication).toHaveCount(1, { timeout: 180_000 });
      await finishFixtureQuestion(page, (step) => {
        stage = `seed-previous-product-history/${step}`;
      });
      stage = "seed-previous-product-history/receipts";
      await expect(rows).toHaveCount(2);
      originalRows = await rows.evaluateAll((nodes) =>
        nodes.map((node) => node.getAttribute("data-message-id")),
      );
    }
    stage = "stop-before-send";
    await page
      .getByRole("button", { name: /Activity/ })
      .filter({ has: page.locator("strong") })
      .click();
    const activity = page.getByRole("dialog", {
      name: "Activity",
      exact: true,
    });
    await activity.getByRole("button", { name: "Stop", exact: true }).click();
    await page
      .getByRole("dialog", { name: "Stop", exact: true })
      .getByRole("button", { name: "Confirm", exact: true })
      .click();
    await expect(
      activity.getByText("Computer · Stopped", { exact: true }),
    ).toBeVisible({ timeout: 180_000 });
    await activity.getByRole("button", { name: "Close", exact: true }).click();
    await expect(activity).toBeHidden();
    if (replacementPackage && replacementImage && originalExecution) {
      stage = "replace-retained-cohort-fixture-key";
      await fixture.replaceFixtureKey();
      stage = "replace-product-after-retirement";
      await assembly.replaceDockerBrowserPackage(
        originalExecution,
        replacementPackage,
        replacementImage,
      );
      await page.goto(`${assembly.generalUrl}${fixture.chatPath}`);
      await expect(rows).toHaveCount(2);
      expect(
        await rows.evaluateAll((nodes) =>
          nodes.map((node) => node.getAttribute("data-message-id")),
        ),
      ).toEqual(originalRows);
    }
    await expect(message).toBeEnabled();
    await expect(message).toHaveAttribute("aria-placeholder", /Send a message/);
    stage = "ordinary-send-and-automatic-start";
    await message.fill(text);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    const count = originalRows.length > 0 ? 2 : 1;
    await expect(publication).toHaveCount(count, { timeout: 180_000 });
    await expect(log.getByText(text, { exact: true })).toHaveCount(count);
    await expect(rows).toHaveCount(count * 2);
    expect(sends).toBe(count);
    const after = await fixture.current();
    expect(after.conversation?.conversationId).toBe(
      before.conversation?.conversationId,
    );
    expect(after.observedNative?.target).toEqual(target);
    expect(await fixture.pendingInputs()).toBe(0);
    if (docker && originalExecution) {
      const successor = await docker.successor(originalExecution);
      if (!successor) throw new Error("Replacement execution was not verified");
      expect(successor.volume).toEqual(originalExecution.volume);
      expect(successor.container).not.toEqual(originalExecution.container);
      expect(await docker.readMarker(successor)).toEqual("saved-original-data");
      expect(await docker.conversationAdmission(successor)).toBe("resume");
      await docker.verifyReplacementCredential(successor);
      expect(await docker.containerAbsent(originalExecution.container)).toBe(
        true,
      );
      expect(
        (
          await rows.evaluateAll((nodes) =>
            nodes.map((node) => node.getAttribute("data-message-id")),
          )
        ).slice(0, originalRows.length),
      ).toEqual(originalRows);
    }
    // Finish the deterministic fixture's question so cleanup owns no waiting
    // responder. This does not attempt unsupported restored-context refresh.
    await finishFixtureQuestion(page, (step) => {
      stage = `finish-owned-fixture-work/${step}`;
    });
    stage = "finish-owned-fixture-work/receipts";
    await expect(rows).toHaveCount(count * 2);
    if (docker && originalExecution) {
      stage = "fresh-after-cutover";
      const retained = fixture;
      const retainedExecution = await docker.current();
      fixture = null;
      await retained.close();
      fixture = await nativeConversation(
        assembly,
        undefined,
        "fresh-after-cutover",
      );
      stage = "fresh-capture-ready";
      const freshFixture = fixture;
      await expect
        .poll(
          async () => {
            const current = await freshFixture.current();
            const ready = current.startup?.sessionReady;
            return (
              ready?.nativeSessionId === "fixture-fresh-thread" &&
              ready.snapshotId === current.conversation?.snapshotId &&
              ready.nativeSessionId === current.conversation?.nativeSessionId
            );
          },
          { timeout: 180_000 },
        )
        .toBe(true);
      stage = "fresh-isolation";
      const fresh = await fixture.current();
      expect(fresh.conversation?.conversationId).not.toBe(
        before.conversation?.conversationId,
      );
      expect(fresh.conversation?.nativeSessionId).not.toBe(
        target?.nativeSessionId,
      );
      const freshExecution = await docker.current();
      expect(freshExecution.volume).not.toBe(retainedExecution.volume);
      expect(await docker.conversationAdmission(freshExecution)).toBe("start");
      await docker.verifyNoRetainedMarker(freshExecution);
      await page.goto(`${assembly.generalUrl}${fixture.chatPath}`);
      const freshText = "Send the first message to the new conversation";
      stage = "fresh-first-delivery";
      await expect(rows).toHaveCount(0);
      await message.fill(freshText);
      await page.getByRole("button", { name: "Send", exact: true }).click();
      await expect(publication).toHaveCount(1, { timeout: 180_000 });
      await expect(log.getByText(freshText, { exact: true })).toHaveCount(1);
      await expect(log.getByText(text, { exact: true })).toHaveCount(0);
      await expect(rows).toHaveCount(2);
      await finishFixtureQuestion(page, (step) => {
        stage = `fresh-after-cutover/${step}`;
      });
      stage = "fresh-after-cutover/receipts";
      expect(sends).toBe(count + 1);
      expect(await fixture.pendingInputs()).toBe(0);
      expect((await fixture.current()).observedNative?.target).toEqual(
        fresh.startup?.sessionReady,
      );
    }
    recordConversationBody(bodyStarted);
  } catch (error) {
    recordConversationBody(bodyStarted);
    let diagnostic = "unavailable";
    try {
      diagnostic = (await fixture?.diagnostics()) ?? "unavailable";
    } catch {
      /* Preserve the original failure. */
    }
    failure = new Error(
      `Stopped-send acceptance failed at ${stage};sends=${sends};activityReads=${activityReads};answers=${answers};answerStatus=${answerStatus};${diagnostic}`,
      { cause: error },
    );
  } finally {
    const cleanup: unknown[] = [];
    for (const close of [
      () => test.step("browser-context-close", () => context.close()),
      () => test.step("native-fixture-close", async () => fixture?.close()),
      () => test.step("assembly-close", () => assembly.close()),
    ]) {
      try {
        await close();
      } catch (error) {
        cleanup.push(error);
      }
    }
    if (cleanup.length)
      throw new AggregateError(
        [...(failure ? [failure] : []), ...cleanup],
        "Stopped-send acceptance cleanup was unconfirmed",
      );
  }
  if (failure) throw failure;
});
