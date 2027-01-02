import { WorkSessionLiveApprovals } from "@chapchoo/rpc-client/wire/computers";
import { expect, test } from "@playwright/test";
import superjson from "superjson";
import { attachmentPresentation, containerUser } from "./chatContainerFixture";
import type { Page } from "@playwright/test";

const preview = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+W1gAAAABJRU5ErkJggg==",
  "base64",
);

async function fixture(page: Page, stopped = false): Promise<string[]> {
  const originalRequests: string[] = [];
  const input = attachmentPresentation(stopped);
  await page.route("**/api/trpc/**", async (route) => {
    const method = new URL(route.request().url()).pathname.split("/").at(-1);
    let value: unknown;
    switch (method) {
      case "auth.identity":
        value = containerUser;
        break;
      case "computers.get": {
        const { initial } = input;
        if (initial.type !== "detail") {
          throw new Error("Fixture requires Agent detail");
        }
        value = initial.agent;
        break;
      }
      case "conversations.activity":
      case "conversations.region":
        value = input.initialConversation;
        break;
      case "conversations.messages":
        value = input.initialMessages;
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
        throw new Error(
          `Unexpected attachment presentation request: ${method}`,
        );
    }
    await route.fulfill({
      json: { result: { data: superjson.serialize(value) } },
    });
  });
  await page.route("**/api/chat-attachments/preview?**", async (route) => {
    const query = new URL(route.request().url()).searchParams;
    expect(query.get("conversationId")).toBe("conversation");
    if (query.get("attachmentId") === "lost") {
      await route.fulfill({
        status: 404,
        headers: { "x-chapchoo-attachment": "missing" },
      });
      return;
    }
    await route.fulfill({ contentType: "image/png", body: preview });
  });
  await page.route("**/api/chat-attachments/original?**", async (route) => {
    const query = new URL(route.request().url()).searchParams;
    expect(query.get("inputId")).toBeNull();
    expect(query.get("messageId")).not.toBeNull();
    const method = route.request().method();
    const file = query.get("attachmentId");
    originalRequests.push(`${method}:${file}`);
    if (file === "lost" || file === "received-photo") {
      await route.fulfill({
        status: 404,
        headers: { "x-chapchoo-attachment": "missing" },
      });
      return;
    }
    await route.fulfill({
      contentType: file === "photo" ? "image/png" : "application/octet-stream",
      headers: { "content-length": String(preview.length) },
      body: method === "HEAD" ? "" : preview,
    });
  });
  await page.goto(
    `/iframe.html?id=chat-container-transport--${stopped ? "stopped-" : ""}attachment-presentation&viewMode=story`,
  );
  return originalRequests;
}

for (const width of [390, 1280]) {
  test(`puts outgoing cards inside the message bubble and browses the exact attachment at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    const reads = await fixture(page);
    const sent = page
      .locator("[data-user-bubble]")
      .filter({ hasText: "Use these files for the cover." });
    const queued = page
      .locator("[data-user-bubble]")
      .filter({ hasText: "Review this while it is waiting." });
    await expect(
      queued.getByRole("button", { name: "Waiting.png" }),
    ).toBeVisible();
    await expect(queued).toHaveCSS("opacity", "0.6");
    const photo = sent.getByRole("button", { name: "Lake.png" });
    await expect(photo.locator("img")).toBeVisible();
    await expect(
      sent.getByRole("button", { name: "Report.pdf" }),
    ).toBeVisible();
    await expect(sent.getByRole("button", { name: "Missing.png" })).toHaveCount(
      0,
    );
    await sent.getByRole("button", { name: "+2 more", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: "Attachments" });
    await expect(dialog.getByRole("listitem")).toHaveCount(4);
    expect(reads).toEqual([]);
    await dialog.getByRole("button", { name: "Missing.png" }).click();
    await expect(dialog.getByText("4 / 4", { exact: true })).toBeVisible();
    await expect(
      dialog.getByText("No saved preview", { exact: true }),
    ).toBeVisible();
    await expect(
      dialog.getByText("The shared original could not be found."),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Next file" }),
    ).toBeDisabled();
    await expect(
      dialog.getByRole("button", { name: "Open original" }),
    ).toHaveCount(0);
    await page.keyboard.press("ArrowLeft");
    await expect(dialog.getByText("3 / 4", { exact: true })).toBeVisible();
    // The fixture returns PNG bytes for this MP4. Keep the original available.
    await expect(dialog.getByText("Cannot play this video.")).toBeVisible();
    expect(reads).toContain("GET:video");
    await expect(
      dialog.getByRole("link", { name: "Download", exact: true }),
    ).toBeVisible();
    await page.keyboard.press("Escape");
    await photo.click();
    await expect(dialog.getByText("1 / 4", { exact: true })).toBeVisible();
    const original = dialog.getByRole("link", {
      name: "Open original",
      exact: true,
    });
    await expect(original).toHaveAttribute("target", "_blank");
    await expect(original).toHaveAttribute(
      "href",
      /messageId=sent.*attachmentId=photo/,
    );
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Cover.png", exact: true }).click();
    await expect(dialog.getByRole("img", { name: "Cover.png" })).toBeVisible();
    await expect(
      dialog.getByText("The shared original could not be found."),
    ).toBeVisible();
    expect(reads.filter((read) => !read.startsWith("HEAD:"))).toEqual([
      "GET:video",
    ]);
  });
}

test("keeps the saved preview separate from power and never wakes on view", async ({
  page,
}) => {
  const reads = await fixture(page, true);
  await page.getByRole("button", { name: "Cover.png", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Attachments" });
  await expect(dialog.getByRole("img", { name: "Cover.png" })).toBeVisible();
  await expect(dialog.getByText("The Computer is off.")).toBeVisible();
  await expect(
    dialog.getByRole("button", { name: "Open original" }),
  ).toBeDisabled();
  await expect(
    dialog.getByRole("button", { name: "Turn on Computer" }),
  ).toBeEnabled();
  expect(reads).toEqual([]);
});

test("limits the composer to two cards and removes a hidden selection from its list", async ({
  page,
}) => {
  await fixture(page);
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Attach files", exact: true }).click();
  await (
    await chooser
  ).setFiles([
    { name: "Draft.png", mimeType: "image/png", buffer: preview },
    {
      name: "Draft.pdf",
      mimeType: "application/pdf",
      buffer: Buffer.from("example"),
    },
    {
      name: "Hidden.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("example"),
    },
  ]);
  const cards = page.getByRole("list", { name: "Selected attachments" });
  await expect(cards.getByRole("listitem")).toHaveCount(2);
  await expect(cards.locator("img")).toBeVisible();
  await expect(cards.getByText("Hidden.txt")).toHaveCount(0);
  await page.getByRole("button", { name: "+1 more", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Selected attachments" });
  await expect(dialog.getByRole("listitem")).toHaveCount(3);
  await dialog.getByRole("button", { name: "Remove Hidden.txt" }).click();
  await expect(dialog.getByRole("listitem")).toHaveCount(2);
  await expect(
    dialog.getByRole("button", { name: "Close attachments" }),
  ).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(
    page.getByRole("textbox", { name: "Message", exact: true }),
  ).toBeFocused();
  await expect(cards.getByRole("listitem")).toHaveCount(2);
});

test("a failed native destination keeps the verified original available to save again", async ({
  page,
}) => {
  await page.goto(
    "/iframe.html?id=chat-container-transport--native-attachment-action-recovery&viewMode=story",
  );
  await page.getByRole("button", { name: "Fixture.txt", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Attachments" });
  const save = dialog.getByRole("button", { name: "Download" });
  await save.click();
  await expect(dialog.getByRole("alert")).toHaveText(
    "Could not save the file. Try another location.",
  );
  await expect(save).toBeEnabled();
  await save.click();
  await expect(page.getByText("Saved fixture")).toHaveCount(1);
  await expect(dialog.getByRole("alert")).toHaveCount(0);
});
