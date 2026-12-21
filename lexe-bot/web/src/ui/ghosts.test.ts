// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { render } from "../test/mount.svelte";
import BotGhost from "./BotGhost.svelte";
import { GHOST_BOX, GHOST_PATHS, MARK_BOX } from "./ghosts";
import { MARK_PATH } from "./mark";

// The app's types leave out Node's, so import Node's modules, and the
// generator that uses them, by names they can't see. Tests run in `web/`.
const fs = "node:fs";
const url = "node:url";
const { readFileSync } = await import(/* @vite-ignore */ fs);
const { pathToFileURL } = await import(/* @vite-ignore */ url);
const generator = pathToFileURL("scripts/ghosts.mjs").href;
const { generate } = await import(/* @vite-ignore */ generator);

describe("ghosts", () => {
  // A hand edit fails this, and so does a change to the generator whose
  // files `node scripts/ghosts.mjs` didn't write again.
  it("are as the generator writes them", () => {
    const files = Object.entries(generate() as Record<string, string>);
    expect(files.length).toBe(3);
    for (const [file, text] of files) {
      expect(readFileSync(file, "utf8"), file).toBe(text);
    }
  });

  it("draw a bot in its shape and color", () => {
    const { target } = render(BotGhost, {
      color: "plum",
      shape: "tall",
      size: 44,
    });
    const svg = target.querySelector("svg");
    expect(svg?.getAttribute("viewBox")).toBe(GHOST_BOX);
    expect(svg?.getAttribute("width")).toBe("44");
    expect(svg?.style.color).toBe("var(--ghost-plum)");
    expect(svg?.querySelector("path")?.getAttribute("d")).toBe(
      GHOST_PATHS.tall,
    );
  });

  // A newer version's color draws grey, and its shape as lexe.bot's own.
  it("draw what this version doesn't know as lexe.bot's ghost", () => {
    const { target } = render(BotGhost, { color: null, shape: null, size: 44 });
    const svg = target.querySelector("svg");
    expect(svg?.getAttribute("viewBox")).toBe(MARK_BOX);
    expect(svg?.style.color).toBe("var(--text-muted)");
    expect(svg?.querySelector("path")?.getAttribute("d")).toBe(MARK_PATH);
  });
});
