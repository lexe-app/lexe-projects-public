// Measures what drawing the fake's render-cost texts costs (`render-cost:<name>`
// in lexe_bot_client::fake), in a release build that `render-cost.config.ts`
// makes. Run by hand, after `just web-wasm` in `..`:
//
//   VITE_LEXE_BOT_CLIENT=fake npx vite build \
//     --config scripts/render-cost.config.ts --outDir <build>
//   node scripts/render-cost.mjs <out> <build> <mode> [name...]
//
// where `mode` is `whole` (answered whole, then the chat opened again) or
// `streamed` (in 200 pieces). Appends a line of JSON per measurement to
// `<out>/results.jsonl`. RC_BROWSERS and RC_SIZES pick browsers and sizes.
//
// The probe and the measurement are `frames.mjs`'.

import { mkdir } from "node:fs/promises";
import { loadavg } from "node:os";
import { chromium, webkit } from "playwright";
import { go, measure, probe, record, send, serve } from "./frames.mjs";

const [out, build, mode, ...names] = process.argv.slice(2);
if (!out || !build || !["whole", "streamed"].includes(mode)) {
  throw new Error(
    "Usage: render-cost.mjs <out> <build> whole|streamed [name...]",
  );
}
const TEXTS = names.length
  ? names
  : [
      "control",
      "prose",
      "math-same",
      "math-inline",
      "math-display",
      "table-tall",
      "table-wide",
      "list",
      "paragraphs",
      "links",
      "bare-urls",
      "footnotes",
      "code-big",
      "code-coloured",
      "code-blocks",
      "code-spans",
      "long-word",
      "long-code",
      "emphasis",
      "headings",
      "math-500",
      "list-999",
      "table-2000",
      "tables-tall",
      "tables-wide",
    ];
const BROWSERS = Object.entries({ chromium, webkit }).filter(([name]) =>
  (process.env.RC_BROWSERS ?? "chromium,webkit").split(",").includes(name),
);
const SIZES = Object.entries({
  desktop: { viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2 },
  phone: {
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 3,
    hasTouch: true,
    isMobile: true,
  },
}).filter(([name]) =>
  (process.env.RC_SIZES ?? "desktop,phone").split(",").includes(name),
);

await mkdir(out, { recursive: true });
const server = await serve(build);
const { url } = server;

try {
  for (const [browserName, type] of BROWSERS) {
    const browser = await type.launch();
    for (const [size, options] of SIZES) {
      for (const text of TEXTS) {
        const context = await browser.newContext({
          ...options,
          colorScheme: "light",
          reducedMotion: "reduce",
        });
        await context.addInitScript(probe);
        const page = await context.newPage();
        const errors = [];
        page.on("pageerror", (e) => errors.push(e.message));
        const cdp =
          browserName === "chromium" ? await context.newCDPSession(page) : null;
        await cdp?.send("Performance.enable");
        const row = (phase, result) =>
          record(
            out,
            { browser: browserName, size, text, phase, result, errors },
            [browserName, size, text],
          );
        try {
          await page.goto(`${url}?fake=signed_in`);
          await page.locator(".splash").waitFor({ state: "detached" });
          // KaTeX's and the highlighter's chunks, styles and fonts.
          await send(page, "render-cost:warm");
          await page.locator(".math.drawn").first().waitFor();
          await page.locator(".tok-keyword").first().waitFor();
          await page.evaluate(() => document.fonts.ready);
          await page.waitForTimeout(1000);

          const sentinel = `End of ${text}:`;
          const keyword =
            mode === "streamed"
              ? `render-cost:${text}:streamed`
              : `render-cost:${text}`;
          const arrived = await measure(page, cdp, { sentinel }, () =>
            send(page, keyword),
          );
          await row(mode, arrived);
          if (mode === "whole" && !arrived.timedOut) {
            const chat = await page.evaluate(() => location.pathname);
            if (!chat.startsWith("/chat/")) throw new Error(`At ${chat}`);
            await page.evaluate(go, "/");
            await page.waitForTimeout(1500);
            const opened = await measure(page, cdp, { sentinel }, () =>
              page.evaluate(go, chat),
            );
            await row("reopened", opened);
          }
        } catch (e) {
          await row("failed", { load: loadavg()[0], error: e.message });
        }
        await context.close();
      }
    }
    await browser.close();
  }
} finally {
  await server.close();
}
