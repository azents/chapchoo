import { WorkSessionLiveApprovals } from "@chapchoo/rpc-client/wire/computers";
import { expect, test } from "@playwright/test";
import superjson from "superjson";
import { installChatChanges } from "./chatChangeFixture";
import {
  containerUser,
  attachmentContainerInput as input,
} from "./chatContainerFixture";

test("Voice feedback fits narrow screens without moving the composer", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await page.goto(
    "/iframe.html?id=chat-conversation--voice-permission&viewMode=story",
  );
  const alert = page.getByRole("alert").filter({ hasText: "마이크" });
  await expect(alert).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  const editor = page.getByRole("textbox");
  const before = await editor.boundingBox();
  const notice = await alert.boundingBox();
  if (!notice || !before) {
    throw new Error("Missing voice feedback or editor");
  }
  expect(notice.x).toBeGreaterThan(0);
  expect(notice.x + notice.width).toBeLessThan(320);
  expect(notice.y + notice.height).toBeLessThan(before.y);
  await alert.getByRole("button", { name: "닫기" }).click();
  await expect(alert).toHaveCount(0);
  expect(await editor.boundingBox()).toEqual(before);
});

// The fixture peer is local Chromium, not an authenticated model provider.
test("Call owns the empty Send slot and only captures for a fresh admission", async ({
  page,
}) => {
  await installChatChanges(page);
  await page.addInitScript(() => {
    const tracks: MediaStreamTrack[] = [];
    Object.defineProperty(navigator.mediaDevices, "getUserMedia", {
      value: () => {
        document.body.dataset.captures = String(tracks.length + 1);
        const errorName = document.body.dataset.captureError;
        if (errorName) {
          return Promise.reject(new DOMException("Capture failed", errorName));
        }
        const stream = new AudioContext().createMediaStreamDestination().stream;
        tracks.push(...stream.getAudioTracks());
        return Promise.resolve(stream);
      },
    });
    document.addEventListener("check-tracks", () => {
      document.body.dataset.tracks = tracks.map((t) => t.readyState).join(",");
    });
  });
  const started = Promise.withResolvers<void>();
  const allow = Promise.withResolvers<void>();
  const ended: string[] = [];
  let starts = 0;
  let offers = 0;
  let captionReads = 0;
  let storedMessages = input.initialMessages;
  const pendingCaption = Promise.withResolvers<void>();
  const releaseCaption = Promise.withResolvers<void>();
  let tab: string | null = null;
  await page.route("**/api/trpc/**", async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    let value: unknown;
    if (
      method === "conversations.callLease" ||
      method === "conversations.exchangeCallOffer" ||
      method === "conversations.readCallCaptions"
    ) {
      const { json: req } = route.request().postDataJSON() as {
        json: {
          tabId: string;
          callId: string;
          sdp: string;
          action: { type: string; callId: string };
        };
      };
      expect(req).toMatchObject({
        agentId: "agent",
        conversationId: "conversation",
      });
      if (!tab) {
        tab = req.tabId;
      }
      expect(req.tabId).toBe(tab);
      if (method === "conversations.readCallCaptions") {
        expect(req.callId).toBe("call-3");
        captionReads++;
        if (captionReads === 2) {
          await route.abort("failed");
          return;
        }
        if (captionReads === 3) {
          await route.fulfill({
            status: 429,
            json: {
              error: {
                json: {
                  code: -32029,
                  message: "Busy",
                  data: { code: "TOO_MANY_REQUESTS", httpStatus: 429 },
                },
              },
            },
          });
          return;
        }
        if (captionReads > 4) {
          pendingCaption.resolve();
          await releaseCaption.promise;
        } else {
          const turns = [
            { role: "user", text: "Provisional user speech" },
            { role: "agent", text: "Provisional **reply**" },
            ...(captionReads === 4
              ? [
                  {
                    role: "user",
                    text: "Speech after a missed response",
                  } as const,
                ]
              : []),
          ] as const;
          storedMessages = {
            ...input.initialMessages,
            through: BigInt(turns.length),
            messages: turns.map((turn, index) => ({
              ...turn,
              id: `speech-${index}`,
              order: BigInt(index + 1),
              receivedAt: BigInt(index + 1),
              voiceCaption: true,
            })),
          };
        }
        value = {
          segments: [],
          ended: captionReads > 4,
          callRetired: captionReads > 4,
        };
      } else if (method === "conversations.exchangeCallOffer") {
        offers++;
        if (req.callId === "call-4" || req.callId === "call-5") {
          await route.fulfill({
            json: {
              result: {
                data: superjson.serialize({
                  adapterUnsupported: req.callId === "call-4",
                  sdp: "",
                }),
              },
            },
          });
          return;
        }
        expect(req.callId).toBe("call-3");
        const sdp = await page.evaluate(async (offer: string) => {
          const peer = new RTCPeerConnection();
          await peer.setRemoteDescription({ type: "offer", sdp: offer });
          const stream = new AudioContext().createMediaStreamDestination()
            .stream;
          const track = stream.getAudioTracks()[0];
          if (!track) {
            throw new Error("Missing fixture audio track");
          }
          peer.addTrack(track, stream);
          await peer.setLocalDescription(await peer.createAnswer());
          if (peer.iceGatheringState !== "complete") {
            await new Promise<void>((resolve) => {
              peer.onicegatheringstatechange = () => {
                if (peer.iceGatheringState === "complete") {
                  resolve();
                }
              };
            });
          }
          return peer.localDescription?.sdp;
        }, req.sdp);
        value = { sdp };
      } else if (req.action.type === "start") {
        const ordinal = ++starts;
        if (ordinal === 1) {
          started.resolve();
          await allow.promise;
        }
        value = {
          type: "admitted",
          callId: `call-${ordinal}`,
          remainingMs: 60000,
        };
      } else if (req.action.type === "end") {
        ended.push(req.action.callId);
        value = { type: "retired" };
      } else {
        throw new Error("Unexpected call action");
      }
    } else {
      switch (method) {
        case "auth.identity":
          value = containerUser;
          break;
        case "computers.get":
          if (input.initial.type !== "detail") {
            throw new Error("Expected detail");
          }
          value = input.initial.agent;
          break;
        case "conversations.region":
        case "conversations.activity":
          value = input.initialConversation;
          break;
        case "conversations.messages":
          value = storedMessages;
          break;
        case "conversations.notificationState":
          value = { agents: [], unreadTotal: 0 };
          break;
        case "conversations.model":
          value = {};
          break;
        case "computers.tasks.command":
          expect(route.request().postDataJSON()).toMatchObject({
            json: { operation: "work_approvals" },
          });
          value = Array.from(
            WorkSessionLiveApprovals.encode(
              WorkSessionLiveApprovals.create(),
            ).finish(),
          );
          break;
        default:
          throw new Error(`Unexpected request: ${method}`);
      }
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(value) } },
    });
  });
  await page.goto(
    "/iframe.html?id=chat-container-transport--attachments&viewMode=story",
  );
  const button = (name: string) =>
    page.getByRole("button", { name, exact: true });
  const editor = page.getByRole("textbox", { name: "Message", exact: true });
  await expect(button("Start voice conversation")).toBeEnabled();
  const callBox = await button("Start voice conversation").boundingBox();
  expect(callBox).toMatchObject({ width: 44, height: 44 });
  await editor.press("Enter");
  await editor.fill("draft");
  await expect(button("Start voice conversation")).toHaveCount(0);
  await expect(button("Send")).toBeEnabled();
  expect(await button("Send").boundingBox()).toEqual(callBox);
  await editor.fill("");
  await page.locator("input[type=file]").setInputFiles({
    name: "call.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("fixture"),
  });
  await expect(button("Start voice conversation")).toHaveCount(0);
  await expect(button("Send")).toBeVisible();
  await page.getByRole("button", { name: /remove.*call\.txt/i }).click();
  expect(starts).toBe(0);
  await button("Start voice conversation").click();
  await started.promise;
  await expect(editor).toHaveCount(0);
  await button("End voice conversation").click();
  allow.resolve();
  await expect.poll(() => ended.slice()).toEqual(["call-1"]);
  expect(await page.locator("body").getAttribute("data-captures")).toBeNull();
  await expect(editor).toBeFocused();
  await page.evaluate(() => {
    document.body.dataset.captureError = "NotAllowedError";
  });
  const editorBox = await editor.boundingBox();
  await button("Start voice conversation").click();
  await expect(
    page.getByRole("alert").filter({ hasText: "Allow microphone" }),
  ).toBeVisible();
  await expect.poll(() => ended.slice()).toEqual(["call-1", "call-2"]);
  expect(await editor.boundingBox()).toEqual(editorBox);
  expect(offers).toBe(0);
  await page.evaluate(() => {
    delete document.body.dataset.captureError;
  });
  await button("Try again").click();
  await button("Mute microphone").click();
  const tracks = () =>
    page.evaluate(() => {
      document.dispatchEvent(new Event("check-tracks"));
      return document.body.dataset.tracks;
    });
  expect(await tracks()).toBe("ended");
  await button("Turn microphone on").click();
  await expect(button("Mute microphone")).toBeEnabled();
  expect(await tracks()).toBe("ended,live");
  const captions = page.locator("[data-voice-caption]");
  await expect(captions.nth(0)).toContainText("Provisional user speech");
  await expect(captions.nth(1)).toContainText("Provisional **reply**");
  await expect(captions.nth(2)).toContainText("Speech after a missed response");
  await pendingCaption.promise;
  releaseCaption.resolve();
  await expect(captions).toHaveCount(3);
  await expect(editor).toBeEnabled();
  expect(await tracks()).toBe("ended,ended");
  await expect
    .poll(() => ended.slice())
    .toEqual(["call-1", "call-2", "call-3"]);
  await expect(button("Start voice conversation")).toBeEnabled();
  expect(offers).toBe(1);
  await button("Start voice conversation").click();
  await expect(
    page.getByRole("alert").filter({ hasText: "doesn’t support calls" }),
  ).toBeVisible();
  await expect(button("Try again")).toHaveCount(0);
  await editor.press("Escape");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(editor).toBeFocused();
  await button("Start voice conversation").click();
  await expect(
    page.getByRole("alert").filter({ hasText: "could not connect" }),
  ).toBeVisible();
  await expect
    .poll(() => ended.slice())
    .toEqual(["call-1", "call-2", "call-3", "call-4", "call-5"]);
  await page.setViewportSize({ width: 393, height: 800 });
  for (const [name, message, callId] of [
    ["NotFoundError", "No microphone found", "call-6"],
    ["NotReadableError", "Couldn’t start the microphone", "call-7"],
  ] as const) {
    await page.evaluate((errorName) => {
      document.body.dataset.captureError = errorName;
    }, name);
    await button("Start voice conversation").click();
    await expect(
      page.getByRole("alert").filter({ hasText: message }),
    ).toBeVisible();
    await expect.poll(() => ended.at(-1)).toBe(callId);
    await expect(editor).toBeFocused();
    await expect(button("Try again")).toBeHidden();
    if (name === "NotFoundError") {
      await page
        .getByRole("alert")
        .getByRole("button", { name: "Close" })
        .click();
      await expect(editor).toBeFocused();
    } else {
      await editor.fill("draft");
      await expect(button("Send")).toBeEnabled();
      await editor.fill("");
    }
    await expect(page.getByRole("alert")).toHaveCount(0);
    expect(offers).toBe(3);
  }
});
