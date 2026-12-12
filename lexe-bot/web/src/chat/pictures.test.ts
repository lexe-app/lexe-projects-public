// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it } from "vitest";
import type {
  AttachmentView,
  BlockContent,
  Client,
  PictureView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import PicturesCard from "./PicturesCard.svelte";

/** Each picture asked of the core, which the test answers. */
const asked: {
  hash: string;
  answer: (bytes: Uint8Array | Error) => void;
}[] = [];
connect({
  subscribe() {},
  dispatch() {},
  picture: (file: AttachmentView) =>
    new Promise<Uint8Array>((resolve, reject) =>
      asked.push({
        hash: file.hash,
        answer: (bytes) =>
          bytes instanceof Error ? reject(bytes) : resolve(bytes),
      }),
    ),
} as unknown as Client);

/** Each Blob drawn, by its object URL, and the URLs revoked. */
const drawn = new Map<string, Blob>();
const revoked: string[] = [];
// Emptied before each test, not after, as the last test's cards are
// unmounted after it.
beforeEach(() => {
  asked.length = 0;
  drawn.clear();
  revoked.length = 0;
  URL.createObjectURL = (blob: Blob) => {
    const url = `blob:test/${drawn.size + 1}`;
    drawn.set(url, blob);
    return url;
  };
  URL.revokeObjectURL = (url: string) => revoked.push(url);
});

type Pictures = Extract<BlockContent, { kind: "pictures" }>;

/** Each test's pictures have hashes of their own, as the cache outlives it. */
let next = 0;
const picture = (
  caption: string | null,
  link: string | null = null,
  media_type = "image/jpeg",
): PictureView => {
  next += 1;
  return {
    file: { hash: `hash-${next}`, name: null, media_type, size: 1000 },
    caption,
    link,
  };
};
const card = (...pictures: PictureView[]): Pictures => ({
  kind: "pictures",
  call: "c1",
  pictures,
});

/** Lets the downloads answered settle, and the card draw them. */
async function settle() {
  for (let i = 0; i < 5; i++) await Promise.resolve();
  flushSync();
}

/** Each picture's box: loading, drawn or gone, its alt and its caption. */
function boxes(target: HTMLElement) {
  return [...target.querySelectorAll(".picture")].map((picture) => {
    const img = picture.querySelector("img");
    const loading = picture.querySelector(".loading");
    const caption = picture.querySelector(".caption");
    return {
      state: img ? "drawn" : loading ? "loading" : "failed",
      alt: img?.alt ?? loading?.getAttribute("aria-label") ?? null,
      src: img?.getAttribute("src") ?? null,
      caption: caption?.textContent ?? null,
      captionHidden: caption?.getAttribute("aria-hidden") ?? null,
    };
  });
}

describe("a card of pictures", () => {
  it("shows a quiet box while each downloads, then the picture", async () => {
    const content = card(picture("Blue mug"), picture(null, null, "image/png"));
    const { target } = render(PicturesCard, { content });
    await settle();
    expect(boxes(target)).toEqual([
      {
        state: "loading",
        alt: "Blue mug",
        src: null,
        caption: "Blue mug",
        captionHidden: "true",
      },
      {
        state: "loading",
        alt: "Picture 2",
        src: null,
        caption: null,
        captionHidden: null,
      },
    ]);
    expect(asked.map((a) => a.hash)).toEqual(
      content.pictures.map((p) => p.file.hash),
    );

    for (const { answer } of asked) answer(new Uint8Array([1, 2, 3]));
    await settle();
    expect(boxes(target).map((b) => [b.state, b.alt, b.src])).toEqual([
      ["drawn", "Blue mug", "blob:test/1"],
      ["drawn", "Picture 2", "blob:test/2"],
    ]);
    // Each Blob is of the type the core gave, from its whitelist.
    expect([...drawn.values()].map((b) => [b.type, b.size])).toEqual([
      ["image/jpeg", 3],
      ["image/png", 3],
    ]);
  });

  it("downloads a picture once however often it shows", async () => {
    const mug = picture("Blue mug");
    const first = render(PicturesCard, { content: card(mug) });
    const second = render(PicturesCard, { content: card(mug, mug) });
    await settle();
    expect(asked.length).toBe(1);
    asked[0].answer(new Uint8Array([1]));
    await settle();
    const states = [first, second].flatMap((c) => boxes(c.target));
    expect(states.map((b) => b.state)).toEqual(["drawn", "drawn", "drawn"]);

    // Once drawn, it is drawn again from memory.
    render(PicturesCard, { content: card(mug) });
    await settle();
    expect(asked.length).toBe(1);

    // Each box's URL is revoked once the box goes.
    second.set({ content: card() });
    expect(revoked.sort()).toEqual(["blob:test/2", "blob:test/3"]);
  });

  it("shows the caption alone if it can't download", async () => {
    const { target } = render(PicturesCard, {
      content: card(picture("Blue mug"), picture(null)),
    });
    await settle();
    expect(asked.length).toBe(2);
    for (const { answer } of asked) answer(new Error("No such file"));
    await settle();
    expect(boxes(target)).toEqual([
      {
        state: "failed",
        alt: null,
        src: null,
        caption: "Blue mug",
        captionHidden: "false",
      },
      {
        state: "failed",
        alt: null,
        src: null,
        caption: null,
        captionHidden: null,
      },
    ]);
    expect(target.querySelector(".box")).toBeNull();
  });

  it("opens a link as a reply's link does, and nothing without one", () => {
    const { target } = render(PicturesCard, {
      content: card(
        picture("Blue mug", "https://shop.example/mugs/blue"),
        picture("Red mug"),
        picture("Bank", "https://bank.example@evil.example/"),
        picture("Script", "javascript:alert(1)"),
      ),
    });
    const links = [...target.querySelectorAll(".picture")].map((p) =>
      p instanceof HTMLAnchorElement
        ? [p.getAttribute("href"), p.target, p.rel]
        : null,
    );
    expect(links).toEqual([
      [
        "https://shop.example/mugs/blue",
        "_blank",
        "noopener noreferrer nofollow",
      ],
      null,
      null,
      null,
    ]);
  });
});
