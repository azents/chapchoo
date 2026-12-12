import type { Page } from "@playwright/test";

// Playwright route.fulfill ends the response. Keep this one stream open so
// each assertion can advance the real decoder without an artificial reconnect.
export async function installChatChanges(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const original = window.fetch.bind(window);
    window.fetch = (input, init) => {
      if (input !== "/api/client/changes") {
        return original(input, init);
      }
      const encoder = new TextEncoder();
      const body = new ReadableStream<Uint8Array>({
        start(controller) {
          const publish = (scope: string): void =>
            controller.enqueue(
              encoder.encode(JSON.stringify({ scope, agentIds: [] }) + "\n"),
            );
          const changed = (): void => publish("account");
          window.addEventListener("chat-fixture-change", changed);
          init?.signal?.addEventListener(
            "abort",
            () => {
              window.removeEventListener("chat-fixture-change", changed);
              controller.close();
            },
            { once: true },
          );
          publish("ready");
        },
      });
      return Promise.resolve(new Response(body));
    };
  });
}

export async function notifyChatChange(page: Page): Promise<void> {
  await page.evaluate(() =>
    window.dispatchEvent(new Event("chat-fixture-change")),
  );
}
