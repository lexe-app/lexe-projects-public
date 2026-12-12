// What `render-cost.mjs` and `draw-cost.mjs` share: a probe of the page's
// frames, and a measurement of the window from an act until the page shows
// what was watched for and is idle again.
//
// The UI's thread is held while no frame comes: a probe records each
// animation frame's time, and a gap of over 50 ms counts as held. Chromium
// also reports long tasks, long animation frames and its own metrics.

import { appendFile } from "node:fs/promises";
import { loadavg } from "node:os";
import { preview } from "vite";

/** A gap between frames longer than this holds the thread, in ms. */
export const HELD = 50;
/** How long the page must stay without a held gap to be idle, in ms. */
const QUIET = 1500;
/** How long what is watched for may take to show, by default, in ms. */
const DEADLINE = 240_000;

/**
 * Runs in the page before its scripts: the frame probe. What it watches for
 * is a reply whose last line starts `sentinel`, else at least `count`
 * elements that `selector` matches, else none that `gone` does, else the
 * next frame; and when each of `marks`' selectors first matches.
 */
export function probe() {
  const rc = {
    frames: [],
    tasks: [],
    loafs: [],
    watch: null,
    seen: null,
    shown: null,
    marked: {},
  };
  window.__rc = rc;
  /**
   * The last line of message `md`: its last paragraph's, before any notes,
   * or the last of the code that holds what is past the parser's bounds.
   */
  rc.lastLine = (md) => {
    let last = md.lastElementChild;
    if (last?.className === "code-block") {
      return last.querySelector("code")?.textContent.split("\n").at(-1);
    }
    if (last?.className === "footnotes") last = last.previousElementSibling;
    return last?.tagName === "P" ? last.firstChild?.nodeValue : null;
  };
  /** The message whose last line is the sentinel. */
  rc.reply = () => {
    const sentinel = rc.watch?.sentinel;
    if (!sentinel) return null;
    const mds = [...document.querySelectorAll(".md")];
    return mds.find((md) => rc.lastLine(md)?.startsWith(sentinel)) ?? null;
  };
  const shows = () => {
    const { sentinel, selector, count, gone } = rc.watch;
    if (sentinel) return rc.reply() !== null;
    if (selector) {
      return document.querySelectorAll(selector).length >= (count ?? 1);
    }
    if (gone) return document.querySelector(gone) === null;
    return true;
  };
  // Each frame's callback by the clock, not by its vsync-aligned stamp,
  // which hides part of a late frame.
  const frame = () => {
    const now = performance.now();
    rc.frames.push(now);
    if (rc.watch && rc.seen === null && shows()) {
      rc.seen = now;
    } else if (rc.seen !== null && rc.shown === null) {
      // The frame that drew it has ended by the next one's callback.
      rc.shown = now;
    }
    for (const [name, selector] of Object.entries(rc.watch?.marks ?? {})) {
      if (!(name in rc.marked) && document.querySelector(selector)) {
        rc.marked[name] = now;
      }
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  const observe = (type, record) => {
    try {
      new PerformanceObserver((list) => {
        for (const e of list.getEntries()) record(e);
      }).observe({ type });
    } catch {
      // Not in this browser.
    }
  };
  observe("longtask", (e) => rc.tasks.push([e.startTime, e.duration]));
  observe("long-animation-frame", (e) =>
    rc.loafs.push([
      e.startTime,
      e.duration,
      e.renderStart,
      e.styleAndLayoutStart,
    ]),
  );
}

/** Starts a window: clears what the probe kept, and watches for `watch`. */
function startWindow(watch) {
  const rc = window.__rc;
  rc.frames = [];
  rc.tasks = [];
  rc.loafs = [];
  rc.watch = watch;
  rc.seen = null;
  rc.shown = null;
  rc.marked = {};
  return performance.now();
}

/** Chromium's own counters, if `cdp` is Chromium's. */
async function metrics(cdp) {
  if (!cdp) return null;
  const { metrics } = await cdp.send("Performance.getMetrics");
  const pick = [
    "JSHeapUsedSize",
    "Nodes",
    "TaskDuration",
    "ScriptDuration",
    "LayoutDuration",
    "RecalcStyleDuration",
  ];
  return Object.fromEntries(
    metrics.filter((m) => pick.includes(m.name)).map((m) => [m.name, m.value]),
  );
}

/** `value`, after `ms`; its timer does not keep node running. */
const later = (ms, value) =>
  new Promise((resolve) => setTimeout(() => resolve(value), ms).unref());

/** Waits until the page is idle with the watched shown, or `deadline`. */
async function untilIdle(page, deadline) {
  const end = Date.now() + deadline;
  for (;;) {
    const left = end - Date.now();
    if (left <= 0) return false;
    const state = await Promise.race([
      page
        .evaluate(
          ([quiet, held]) => {
            const { frames, shown } = window.__rc;
            const now = performance.now();
            if (shown === null || now - shown < quiet) return false;
            const last = frames.at(-1) ?? 0;
            if (now - last > held) return false;
            for (
              let i = frames.length - 1;
              i > 0 && frames[i] > now - quiet;
              i--
            ) {
              if (frames[i] - frames[i - 1] > held) return false;
            }
            return true;
          },
          [QUIET, HELD],
        )
        // One that loses the race may reject once the page closes.
        .catch(() => false),
      later(left, "late"),
    ]);
    if (state === "late") return false;
    if (state) return true;
    await page.waitForTimeout(250);
  }
}

/**
 * Measures one window: `act` starts it; it ends idle with `watch` shown, or
 * at `deadline` with what was held until then.
 */
export async function measure(page, cdp, watch, act, deadline = DEADLINE) {
  const before = await metrics(cdp);
  const load = loadavg()[0];
  const start = await page.evaluate(startWindow, watch);
  await act();
  const shown = await untilIdle(page, deadline);
  const reported = page
    .evaluate(
      ([start, held]) => {
        const rc = window.__rc;
        const gaps = [];
        for (let i = 1; i < rc.frames.length; i++) {
          const gap = rc.frames[i] - rc.frames[i - 1];
          if (gap > held) gaps.push([rc.frames[i - 1] - start, gap]);
        }
        const reply = rc.reply();
        const count = (s) => reply?.querySelectorAll(s).length ?? 0;
        return {
          shownAfter: rc.shown - start,
          marked: Object.fromEntries(
            Object.entries(rc.marked).map(([name, at]) => [name, at - start]),
          ),
          gaps,
          tasks: rc.tasks.map(([at, d]) => [at - start, d]),
          loafs: rc.loafs.map(([at, d, render, style]) => [
            at - start,
            d,
            render ? render - at : null,
            style ? style - at : null,
          ]),
          sentinel: reply && rc.lastLine(reply),
          dom: {
            page: document.getElementsByTagName("*").length,
            reply: reply?.getElementsByTagName("*").length ?? 0,
            height: reply?.scrollHeight ?? 0,
            drawn: count(".math.drawn"),
            undrawn: count(".math:not(.drawn)"),
            coloured: count("[class^=tok-]"),
          },
        };
      },
      [start, HELD],
    )
    .catch(() => null);
  // A page still held past the deadline may not answer.
  const report = await Promise.race([reported, later(60_000, null)]);
  if (!report) return { load, timedOut: true };
  const after = await metrics(cdp);
  const delta =
    before &&
    Object.fromEntries(
      Object.entries(after).map(([k, v]) => [
        k,
        k.endsWith("Duration") ? Math.round((v - before[k]) * 1000) : v,
      ]),
    );
  const held = report.gaps.reduce((sum, [, gap]) => sum + gap, 0);
  const longest = Math.max(0, ...report.gaps.map(([, gap]) => gap));
  return {
    load,
    held,
    longest,
    ...report,
    chromium: delta,
    ...(shown ? {} : { timedOut: true }),
  };
}

/** Sends `text` from the composer. */
export async function send(page, text) {
  await page.locator("#composer-text").fill(text);
  await page.getByRole("button", { name: "Send" }).click();
}

/** Goes to `path` as the browser's back and forward buttons do. */
export function go(path) {
  history.pushState(null, "", path);
  dispatchEvent(new PopStateEvent("popstate"));
}

/** Serves the build in `build`: its address, and how to stop it. */
export async function serve(build) {
  const server = await preview({
    configFile: false,
    root: build,
    build: { outDir: build },
    preview: { host: "127.0.0.1", port: 4517 },
    logLevel: "warn",
  });
  return { url: server.resolvedUrls.local[0], close: () => server.close() };
}

/**
 * Appends `row`, whose `result` a measurement gave, to `<out>/results.jsonl`,
 * and prints it on a line, with what `label` names it by.
 */
export async function record(out, row, label) {
  await appendFile(`${out}/results.jsonl`, `${JSON.stringify(row)}\n`);
  const r = (v) => (typeof v === "number" ? Math.round(v) : v);
  const m = row.result;
  const task = m.chromium?.TaskDuration;
  console.log(
    [
      ...label,
      row.phase,
      m.error ??
        `${m.timedOut ? "TIMED OUT " : ""}held ${r(m.held)} longest ${r(m.longest)} shown ${r(m.shownAfter)}${task === undefined ? "" : ` task ${task}`}`,
      `load ${m.load.toFixed(1)}`,
      m.sentinel ?? "",
    ].join(" | "),
  );
}
