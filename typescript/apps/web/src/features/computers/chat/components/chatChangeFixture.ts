import type { Page } from "@playwright/test";

// Playwright route.fulfill ends the response. Keep this one stream open so
// each assertion can advance the real decoder without an artificial reconnect.
export async function installChatChanges(
  page: Page,
  ready = true,
): Promise<void> {
  await page.addInitScript((initiallyReady) => {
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
          const connected = (): void => publish("ready");
          window.addEventListener("chat-fixture-change", changed);
          if (!initiallyReady) {
            window.addEventListener("chat-fixture-ready", connected, {
              once: true,
            });
          }
          init?.signal?.addEventListener(
            "abort",
            () => {
              window.removeEventListener("chat-fixture-change", changed);
              window.removeEventListener("chat-fixture-ready", connected);
              controller.close();
            },
            { once: true },
          );
          if (initiallyReady) {
            connected();
          }
        },
      });
      return Promise.resolve(new Response(body));
    };
  }, ready);
}

export async function notifyChatChange(page: Page): Promise<void> {
  await page.evaluate(() =>
    window.dispatchEvent(new Event("chat-fixture-change")),
  );
}
