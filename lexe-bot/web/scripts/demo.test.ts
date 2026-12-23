import { createHash } from "node:crypto";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { demoTapes, devTapes } from "../demo.ts";

let root: string;

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "demo-tapes-"));
  vi.stubEnv("LEXE_BOT_DEMO_LOCAL", "1");
});

afterEach(() => {
  vi.unstubAllEnvs();
  rmSync(root, { recursive: true, force: true });
});

// Only the index frame is needed to decide which files to serve.
function recording(slug: string, major = 1) {
  const dir = join(root, slug);
  mkdirSync(dir);
  function part(stem: string, kind: number, index: unknown) {
    const data = Buffer.from(JSON.stringify(index));
    const header = Buffer.alloc(18);
    header.write("LBDT");
    header.writeUInt16BE(major, 4);
    header[8] = kind;
    header.writeUInt32BE(data.length, 14);
    const bytes = Buffer.concat([header, data]);
    const hash = createHash("sha256").update(bytes).digest("hex").slice(0, 16);
    const name = `${stem}.${hash}.lbdt`;
    writeFileSync(join(dir, name), bytes);
    return name;
  }
  const desktop = part("desktop-1-1", 2, { connection: 1, step: 1 });
  const chat = part("chat", 1, {
    slug,
    title: slug,
    steps: [{ desktop: [desktop], pictures: null }],
  });
  return { story: { slug, title: slug, chat }, desktop };
}

it.each(["missing desktop", "newer major"])(
  "isolates a %s in development and refuses the build",
  (failure) => {
    const first = recording("one", failure === "newer major" ? 2 : 1);
    if (failure === "missing desktop") rmSync(join(root, "one", first.desktop));
    const second = recording("two");
    const list = [first.story, second.story];
    writeFileSync(join(root, "stories.json"), JSON.stringify(list));

    const read = devTapes(root);
    expect(read("tapes/stories.json")).toBe(JSON.stringify(list));
    expect(read(`tapes/one/${first.story.chat}`)).toBeUndefined();
    expect(read(`tapes/one/${first.desktop}`)).toBeUndefined();
    for (const file of [second.story.chat, second.desktop]) {
      expect(read(`tapes/two/${file}`)).toEqual(
        readFileSync(join(root, "two", file)),
      );
    }
    expect(() => demoTapes(true, "demo", root)).toThrow();
  },
);

it.each(["malformed", "duplicate"])(
  "keeps a %s manifest out of ordinary fake startup",
  (failure) => {
    const { story } = recording("one");
    const data = failure === "malformed" ? "[" : JSON.stringify([story, story]);
    writeFileSync(join(root, "stories.json"), data);

    expect(demoTapes(false, "fake", root)).toBeTruthy();
    expect(demoTapes(true, "fake", root)).toBe(false);
    const read = devTapes(root);
    expect(() => read("tapes/stories.json")).toThrow();
    expect(() => demoTapes(true, "demo", root)).toThrow();
  },
);

it("serves only the selected files and manifest fields", () => {
  const { story } = recording("one");
  const other = recording("two");
  writeFileSync(join(root, "one", "raw.lbdt"), "unused");
  writeFileSync(
    join(root, "stories.json"),
    JSON.stringify([{ ...story, extra: "unused" }]),
  );
  const read = devTapes(root);
  expect(read("tapes/stories.json")).toBe(JSON.stringify([story]));
  expect(read("tapes/one/raw.lbdt")).toBeUndefined();
  expect(read(`tapes/two/${other.story.chat}`)).toBeUndefined();
  expect(read(`tapes/one/../two/${other.story.chat}`)).toBeUndefined();
  expect(demoTapes(true, "demo", root)).toBeTruthy();
});
