// Measures what the rest of a chat costs to draw, beyond a reply's text: a
// command's output as it streams, a long result in one line, a long chat, a
// person's long message, a large file, many chats, a large folder. Each
// scene plays a `render-cost:` scene of lexe_bot_client::fake in the build
// that `render-cost.mjs` measures (see there), at a desktop's size:
//
//   node scripts/draw-cost.mjs <out> <build> [scene...]
//
// Appends a line of JSON per measurement to `<out>/results.jsonl`.
// RC_BROWSERS picks the browsers. The probe and the measurement are
// `frames.mjs`'.

import { mkdir } from "node:fs/promises";
import { loadavg } from "node:os";
import { chromium, webkit } from "playwright";
import { go, measure, probe, record, send, serve } from "./frames.mjs";

const [out, build, ...names] = process.argv.slice(2);
if (!out || !build) {
  throw new Error("Usage: draw-cost.mjs <out> <build> [scene...]");
}
const BROWSERS = Object.entries({ chromium, webkit }).filter(([name]) =>
  (process.env.RC_BROWSERS ?? "chromium,webkit").split(",").includes(name),
);
/** How long a scene's step may take, in ms. */
const LONG = 15 * 60_000;

/** The sentinel that ends scene or text `name`'s reply. */
const end = (name) => `End of ${name}:`;

/** A person's message of `size` bytes: `prose`, or one unbroken line. */
function message(size, prose) {
  if (!prose) return "a".repeat(size);
  const words = "the notes say what changed this week and what to do next";
  const sentence = `${words[0].toUpperCase()}${words.slice(1)}. `;
  const paragraph = `${sentence.repeat(6).trim()}\n\n`;
  return paragraph.repeat(Math.ceil(size / paragraph.length)).slice(0, size);
}

/** Each scene, by name: what it does in a page with a chat open. */
const SCENES = {};

for (const size of ["100k", "1m", "5m"]) {
  // A command that prints `size`: while it runs, and once it is done.
  SCENES[`output-${size}`] = async ({ name, phase }) => {
    const watch = { sentinel: end(name), marks: { done: ".tool .pill.ok" } };
    await phase("streamed", watch, (page) => send(page, `render-cost:${name}`));
  };
}

for (const size of ["1m", "5m"]) {
  for (const all of [false, true]) {
    // The same, opened as soon as it shows; with all its lines, if `all`.
    SCENES[`output-${size}-${all ? "all" : "open"}`] = async ({ phase }) => {
      const name = `output-${size}`;
      const marks = { open: ".tool pre.output", done: ".tool .pill.ok" };
      await phase("streamed", { sentinel: end(name), marks }, async (page) => {
        await send(page, `render-cost:${name}`);
        await page.locator(".tool button.toggle[aria-expanded=false]").click();
        if (!all) return;
        // Its label changes with each chunk, which a click would wait out.
        await page.locator(".tool button.more").waitFor();
        await page.evaluate(() =>
          document.querySelector(".tool button.more").click(),
        );
      });
    };
  }
}

for (const size of ["50k", "150k", "250k", "400k"]) {
  // A result in one line: drawn as it comes, closed, and as the chat opens
  // again, closed and open.
  SCENES[`result-${size}`] = async ({ name, page, phase, reopen }) => {
    const sentinel = end(name);
    const toggle = page.locator(".tool button.toggle").last();
    await phase("arrived", { sentinel }, (page) =>
      send(page, `render-cost:${name}`),
    );
    await reopen("reopened closed", { sentinel });
    await phase("opened", { selector: ".tool pre.output" }, () =>
      toggle.click(),
    );
    await reopen("reopened open", { sentinel });
    await phase("closed", { gone: ".tool pre.output" }, () => toggle.click());
  };
  if (size === "250k") continue;
  // The same, with a reply after it that scrolls it out of view.
  SCENES[`result-${size}-above`] = async ({ name, page, phase, reopen }) => {
    const sentinel = end(name);
    await phase("arrived", { sentinel }, (page) =>
      send(page, `render-cost:${name}`),
    );
    await reopen("reopened", { sentinel });
    const drawn = await page.locator(".tool").count();
    await phase(
      `scrolled (drawn before: ${drawn})`,
      {
        selector: ".tool",
      },
      (page) =>
        page.evaluate(() => {
          document.querySelector("section.scroller").scrollTop = 0;
        }),
    );
  };
}

/**
 * A chat of `n` messages: read, opened again, then an answer streamed in
 * 200 pieces; first with a file of 2 MiB open on its home, if `file`.
 */
function longChat(n, file) {
  return async ({ page, phase, reopen }) => {
    if (file) {
      await phase("files", { sentinel: end("files") }, (page) =>
        send(page, "render-cost:files"),
      );
      const chat = await page.evaluate(() => location.pathname);
      await phase("file opened", { selector: "pre.text" }, (page) =>
        page.evaluate(go, "/files?path=render-cost&file=render-cost/lines.txt"),
      );
      await page.evaluate(go, chat);
      await page.locator("#composer-text").waitFor();
      await page.waitForTimeout(1500);
    }
    const sentinel = end(`chat-${n}`);
    await phase(
      "read",
      { sentinel },
      (page) => send(page, `render-cost:chat-${n}`),
      LONG,
    );
    await reopen("reopened", { sentinel });
    await phase("streamed", { sentinel: end("answer-1k") }, (page) =>
      send(page, "render-cost:answer-1k:streamed"),
    );
  };
}
for (const n of [0, 200, 1_000, 5_000]) {
  SCENES[`chat-${n}`] = longChat(n, false);
  SCENES[`chat-${n}-file`] = longChat(n, true);
}

for (const size of ["100k", "1m"]) {
  for (const kind of ["prose", "line"]) {
    // Another device's message: drawn as it comes, as the chat opens again,
    // and all of it, if it shows cut.
    SCENES[`user-${size}-${kind}`] = async ({ name, page, phase, reopen }) => {
      const sentinel = end(name);
      await phase("drawn", { sentinel }, (page) =>
        send(page, `render-cost:${name}`),
      );
      await reopen("reopened", { sentinel });
      const more = page.locator(".user button[aria-expanded]");
      if (!(await more.count())) return;
      await phase(
        "opened",
        { selector: ".user button[aria-expanded=true]" },
        () => more.click(),
      );
    };
  }
}

for (const kind of ["prose", "line"]) {
  // A person's message of 99,000 characters: written (as if pasted), then
  // sent.
  SCENES[`composer-99k-${kind}`] = async ({ phase }) => {
    const sentinel = end("user");
    const text = `render-cost:user ${message(99_000, kind === "prose")}`;
    await phase("written", {}, (page) =>
      page.locator("#composer-text").fill(text),
    );
    await phase("sent", { sentinel }, (page) =>
      page.getByRole("button", { name: "Send" }).click(),
    );
  };
}

// A paste that would take the composer's text past the cap.
SCENES["paste-over-cap"] = async ({ phase }) => {
  const text = message(101_000, true);
  await phase("pasted", { selector: ".composer .files li" }, (page) =>
    page.evaluate((text) => {
      const field = document.querySelector("#composer-text");
      const clipboardData = new DataTransfer();
      clipboardData.setData("text/plain", text);
      field.focus();
      const init = { clipboardData, bubbles: true, cancelable: true };
      field.dispatchEvent(new ClipboardEvent("paste", init));
    }, text),
  );
};

for (const file of ["lines", "one-line"]) {
  // A text file of 2 MiB, opened from its folder.
  SCENES[`file-${file}`] = async ({ page, phase }) => {
    await phase("files", { sentinel: end("files") }, (page) =>
      send(page, "render-cost:files"),
    );
    await page.evaluate(go, "/files?path=render-cost");
    const entry = page.locator(`[data-entry="${file}.txt"]`);
    await entry.waitFor();
    await page.waitForTimeout(1500);
    await phase("opened", { selector: "pre.text" }, () => entry.click());
  };
}

for (const n of [500, 5_000]) {
  // `n` chats more in the sidebar: read, an answer streamed, and the account
  // unlocked.
  SCENES[`chats-${n}`] = async ({ name, page, phase }) => {
    await phase(
      "read",
      { sentinel: end(name) },
      (page) => send(page, `render-cost:${name}`),
      LONG,
    );
    await phase("streamed", { sentinel: end("answer-1k") }, (page) =>
      send(page, "render-cost:answer-1k:streamed"),
    );
    await page.locator(".account[aria-haspopup=menu]").click();
    await page.getByRole("menuitem", { name: "Lock" }).click();
    const password = page.locator("input[type=password]").first();
    await password.fill("password");
    await page.waitForTimeout(1500);
    await phase(
      "unlocked",
      { selector: "ul.chats li", count: n },
      (page) => page.getByRole("button", { name: "Unlock" }).click(),
      LONG,
    );
  };
}

// A folder of 1,000 files, opened.
SCENES["dir-1000"] = async ({ page, phase }) => {
  await phase("files", { sentinel: end("files") }, (page) =>
    send(page, "render-cost:files"),
  );
  await page.evaluate(go, "/files?path=render-cost");
  const many = page.locator('[data-entry="many"]');
  await many.waitFor();
  await page.waitForTimeout(1500);
  await phase("listed", { selector: "ul.entries a.entry", count: 1_000 }, () =>
    many.click(),
  );
};

const scenes = names.length ? names : Object.keys(SCENES);
for (const name of scenes) {
  if (!SCENES[name]) throw new Error(`No scene ${name}`);
}

await mkdir(out, { recursive: true });
const server = await serve(build);
try {
  for (const [browserName, type] of BROWSERS) {
    const browser = await type.launch();
    for (const name of scenes) {
      const context = await browser.newContext({
        viewport: { width: 1280, height: 800 },
        deviceScaleFactor: 2,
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
          { browser: browserName, scene: name, phase, result, errors },
          [browserName, name],
        );
      // A phase past its deadline ends the scene.
      const phase = async (label, watch, act, deadline) => {
        const result = await measure(
          page,
          cdp,
          watch,
          () => act(page),
          deadline,
        );
        await row(label, result);
        if (result.timedOut) throw new Error(`${label}: timed out`);
      };
      // The chat opened again, from the chats' page.
      const reopen = async (label, watch) => {
        const chat = await page.evaluate(() => location.pathname);
        if (!chat.startsWith("/chat/")) throw new Error(`At ${chat}`);
        await page.evaluate(go, "/");
        await page.waitForTimeout(1500);
        await phase(label, watch, (page) => page.evaluate(go, chat));
      };
      try {
        await page.goto(`${server.url}?fake=connections_none`);
        await page.locator(".splash").waitFor({ state: "detached" });
        // KaTeX's and the highlighter's chunks, styles and fonts.
        await send(page, "render-cost:warm");
        await page.locator(".math.drawn").first().waitFor();
        await page.locator(".tok-keyword").first().waitFor();
        await page.evaluate(() => document.fonts.ready);
        await page.waitForTimeout(1000);
        await SCENES[name]({ name, page, phase, reopen });
      } catch (e) {
        await row("failed", { load: loadavg()[0], error: e.message });
      }
      await context.close();
    }
    await browser.close();
  }
} finally {
  await server.close();
}
