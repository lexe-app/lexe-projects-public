// @vitest-environment happy-dom
import { flushSync, tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AttachmentView,
  Block,
  BlockContent,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import {
  endPictureSession,
  forgetThumbnails,
  keepThumbnail,
  measured,
  pickedThumbnail,
  thumbnail,
} from "./attached";
import BlockView from "./BlockView.svelte";
import Composer from "./Composer.svelte";
import { draftOf } from "./drafts.svelte";
import { closeViewer, viewerBlocks } from "./viewer.svelte";

const { client, saved } = vi.hoisted(() => ({
  client: {
    attach: vi.fn(),
    attachedPicture: vi.fn(),
    download: vi.fn(),
  },
  saved: [] as [string, unknown][],
}));
vi.mock("../lib/views.svelte", () => ({
  connected: async () => client,
  dispatch: () => {},
  onAccountGone: () => () => {},
  onChatGone: () => () => {},
  setSettings: () => {},
  views: {
    chat: null,
    composer: null,
    homes: [],
    models: [],
    settings: null,
  },
}));
vi.mock("../files/download", () => ({
  download: (name: string, content: unknown) => saved.push([name, content]),
}));
// The core's check passes any bytes but those that say "refused".
vi.mock("../../wasm/lexe_bot_wasm.js", () => ({
  maxAttachments: () => 10,
  maxAttachmentBytes: () => 33_030_140,
  attachedPictureHead: () => 1 << 20,
  attachedPictureSize: (_: string, head: Uint8Array) => {
    const name = new TextDecoder().decode(head);
    if (name === "refused") return undefined;
    return new Uint32Array(
      name.startsWith("wide-") ? [16000, 2400] : [4000, 3000],
    );
  },
}));

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 5_000, interval: 5 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** Each test's files have hashes of their own, as the cache outlives it. */
let next = 0;
const file = (name: string, media_type: string): AttachmentView => {
  next += 1;
  return { hash: `hash-${next}`, name, media_type, size: 180_000 };
};

/** Each Blob drawn, by its object URL. */
const drawn = new Map<string, Blob>();
beforeEach(() => {
  saved.length = 0;
  drawn.clear();
  // happy-dom can't decode a picture, so a thumbnail is the whole picture,
  // as in a browser that can't make one small.
  vi.stubGlobal("OffscreenCanvas", undefined);
  URL.createObjectURL = (blob: Blob) => {
    const url = `blob:test/${drawn.size + 1}`;
    drawn.set(url, blob);
    return url;
  };
  URL.revokeObjectURL = () => {};
  // A picture's bytes are its name, as the core gives them.
  client.attachedPicture.mockImplementation(async (file: AttachmentView) =>
    new TextEncoder().encode(file.name ?? ""),
  );
});
afterEach(() => {
  closeViewer();
  endPictureSession();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
  draftOf(null).clear();
});

/** The words of the Blob that `img` draws. */
const shows = async (img: Element | null | undefined) =>
  drawn.get(img?.getAttribute("src") ?? "")?.text();

/** `content` as a chat's block, shown. */
function show(content: BlockContent, key = "k") {
  const block: Block = { key, at: null, content };
  const shown = render(BlockView, {
    block,
    chat: "c1",
    running: false,
    endsTurn: true,
    effectsAfter: () => [],
    effectsAfterMessage: () => [],
    turnMessage: null,
  });
  const thumbs = () => [
    ...shown.target.querySelectorAll<HTMLButtonElement>(".pictures .thumb"),
  ];
  const chips = () =>
    [...shown.target.querySelectorAll(".files li, .pictures .chip")].map(words);
  return { ...shown, thumbs, chips };
}

const sent = (text: string, attachments: AttachmentView[]): BlockContent => ({
  kind: "user",
  node: "n1",
  text,
  shown: [{ kind: "paragraph", inlines: [{ kind: "text", text }] }],
  attachments,
  mine: true,
  routine: null,
  continues: false,
  branches: null,
  cost: null,
});

describe("a message's pictures", () => {
  it("show as thumbnails above its text, and other files as chips", async () => {
    const beach = file("beach.png", "image/png");
    const report = file("report.pdf", "application/pdf");
    const { target, thumbs, chips } = show(sent("Look", [report, beach]));
    const order = [...target.querySelectorAll(".pictures, .bubble, .files")];
    expect(order.map((e) => e.className.split(" ")[0])).toEqual([
      "pictures",
      "bubble",
      "files",
    ]);
    expect(thumbs().map((b) => b.getAttribute("aria-label"))).toEqual([
      "Picture beach.png",
    ]);
    expect(chips()).toEqual(["report.pdf 180 KB"]);
    // A lone picture keeps its shape, and is a plain tile until drawn.
    expect(thumbs()[0].classList.contains("lone")).toBe(true);
    await until(() => {
      flushSync();
      expect(thumbs()[0].querySelector("img")).not.toBeNull();
    });
    expect(await shows(thumbs()[0].querySelector("img"))).toBe("beach.png");
  });

  it("are square tiles when there are more than one", () => {
    const names = ["a.jpg", "b.gif", "c.webp"];
    const types = ["image/jpeg", "image/gif", "image/webp"];
    const files = names.map((name, i) => file(name, types[i]));
    const { thumbs } = show(sent("", files));
    expect(thumbs()).toHaveLength(3);
    expect(thumbs().some((b) => b.classList.contains("lone"))).toBe(false);
  });

  it("are chips that download them, if they can't be drawn", async () => {
    client.attachedPicture.mockRejectedValue({ message: "Not a picture" });
    client.download.mockResolvedValue(new Uint8Array([1]));
    const beach = file("beach.png", "image/png");
    const { target, thumbs, chips } = show(sent("", [beach]));
    await until(() => {
      flushSync();
      expect(chips()).toEqual(["beach.png 180 KB"]);
    });
    expect(thumbs()).toHaveLength(0);
    target.querySelector<HTMLButtonElement>(".chip button")!.click();
    await until(() =>
      expect(saved.map(([name]) => name)).toEqual([beach.name]),
    );
  });

  it("accepts APNG and JPG, but checks a new type for the same bytes", async () => {
    const png = file("waves.apng", "image/apng");
    const jpg = file("sun.jpg", "image/jpg");
    const wrong = { ...png, name: "waves.jpg", media_type: "image/jpeg" };
    client.attachedPicture.mockImplementation(async (file: AttachmentView) => {
      if (file.media_type === "image/jpeg") throw new Error("Wrong type");
      return new TextEncoder().encode(file.name ?? "");
    });
    const { thumbs, chips } = show(sent("", [png, jpg, wrong]));
    await until(() => {
      flushSync();
      expect(chips()).toEqual(["waves.jpg 180 KB"]);
    });
    expect(thumbs()).toHaveLength(2);
    expect(await shows(thumbs()[0].querySelector("img"))).toBe("waves.apng");
    expect(await shows(thumbs()[1].querySelector("img"))).toBe("sun.jpg");
  });

  it("forgets pending local thumbnails and doesn't cache whole large files", async () => {
    const png = file("beach.png", "image/png");
    const pending = Promise.withResolvers<Blob>();
    keepThumbnail(png, pending.promise);
    forgetThumbnails();
    pending.resolve(new Blob(["gone"]));
    await pending.promise;
    const made = await thumbnail(png);
    expect(await made.text()).toBe("beach.png");
    expect(await thumbnail(png)).toBe(made);
    const large = file("large.png", "image/png");
    client.attachedPicture.mockResolvedValue(new Uint8Array((1 << 20) + 1));
    await thumbnail(large);
    await thumbnail(large);
    expect(client.attachedPicture).toHaveBeenCalledTimes(3);
  });

  it("starts a new session before the old download ends and skips its queue", async () => {
    const first = file("first.png", "image/png");
    const queued = file("queued.png", "image/png");
    const fresh = file("fresh.png", "image/png");
    const held = Promise.withResolvers<Uint8Array>();
    client.attachedPicture.mockReturnValueOnce(held.promise);
    const old = Promise.allSettled([thumbnail(first), thumbnail(queued)]);
    const picked = pickedThumbnail(
      new File(["local"], "local.jpg", { type: "image/jpeg" }),
    );
    const released = vi.fn();
    picked.then(released);
    await until(() =>
      expect(client.attachedPicture).toHaveBeenCalledWith(first),
    );
    endPictureSession();
    const started = thumbnail(fresh);
    await until(() =>
      expect(client.attachedPicture).toHaveBeenCalledWith(fresh),
    );
    expect(await (await started).text()).toBe("fresh.png");
    expect(released).toHaveBeenCalledWith(null);
    held.resolve(new Uint8Array());
    expect((await old).map((result) => result.status)).toEqual([
      "rejected",
      "rejected",
    ]);
    expect(client.attachedPicture.mock.calls).toEqual([[first], [fresh]]);
  });

  it("keeps the other draft's queued thumbnail after a chat deletion", async () => {
    const held = Promise.withResolvers<Uint8Array>();
    client.attachedPicture.mockReturnValueOnce(held.promise);
    const first = thumbnail(file("first.png", "image/png"));
    const draft = draftOf("other");
    draft.fill("", [file("other.png", "image/png")]);
    await until(() => expect(client.attachedPicture).toHaveBeenCalledTimes(1));
    forgetThumbnails();
    held.resolve(new Uint8Array());
    await first;
    expect(await (await draft.files[0].thumbnail)?.text()).toBe("other.png");
    draft.clear();
  });

  it("download one at a time, as each holds its picture's bytes", async () => {
    const asked: (() => void)[] = [];
    client.attachedPicture.mockImplementation(
      (file: AttachmentView) =>
        new Promise((resolve) =>
          asked.push(() => resolve(new TextEncoder().encode(file.name ?? ""))),
        ),
    );
    const files = ["a.png", "b.png", "c.png"].map((n) => file(n, "image/png"));
    show(sent("", files));
    await until(() => expect(asked).toHaveLength(1));
    asked[0]();
    await until(() => expect(asked).toHaveLength(2));
    // The third waits for the second.
    await tick();
    expect(asked).toHaveLength(2);
    asked[1]();
    await until(() => expect(asked).toHaveLength(3));
    asked[2]();
  });

  it("are decoded near their thumbnail's size, which the header gives", async () => {
    // The core reads 4000x3000 from each header, and at a density of 2 a
    // thumbnail's shorter side is 480 pixels.
    vi.stubGlobal("devicePixelRatio", 2);
    const canvases: number[][] = [];
    vi.stubGlobal(
      "OffscreenCanvas",
      class {
        constructor(width: number, height: number) {
          canvases.push([width, height]);
        }
        getContext = () => ({ drawImage: () => {} });
        convertToBlob = async ({ type }: { type: string }) =>
          new Blob(["small"], { type });
      },
    );
    // The second is turned on its side by its EXIF orientation.
    const decode = vi
      .fn()
      .mockResolvedValueOnce({ width: 640, height: 480, close: () => {} })
      .mockResolvedValueOnce({ width: 640, height: 853, close: () => {} });
    vi.stubGlobal("createImageBitmap", decode);
    const wide = await thumbnail(file("wide.jpg", "image/jpeg"));
    const tall = await thumbnail(file("tall.png", "image/png"));
    const asked = {
      imageOrientation: "from-image",
      resizeWidth: 640,
      resizeQuality: "high",
    };
    expect(decode.mock.calls.map(([, options]) => options)).toEqual([
      asked,
      asked,
    ]);
    expect(canvases).toEqual([
      [640, 480],
      [480, 640],
    ]);
    expect([wide.type, tall.type]).toEqual(["image/jpeg", "image/png"]);
  });

  it("bounds panorama decodes and canvases whichever way EXIF turns them", async () => {
    vi.stubGlobal("devicePixelRatio", 3);
    const canvases: number[][] = [];
    vi.stubGlobal(
      "OffscreenCanvas",
      class {
        constructor(w: number, h: number) {
          canvases.push([w, h]);
        }
        getContext = () => ({ drawImage: () => {} });
        convertToBlob = async () => new Blob();
      },
    );
    for (const ratio of [16000 / 2400, 2400 / 16000]) {
      const decode = vi.fn((_: Blob, options: ImageBitmapOptions) => {
        const width = options.resizeWidth!;
        const height = Math.ceil(width / ratio);
        return { width, height, close: () => {} };
      });
      vi.stubGlobal("createImageBitmap", decode);
      await thumbnail(file("wide-pano.jpg", "image/jpeg"));
      const { width, height } = decode.mock.results[0].value;
      expect(width * height).toBeLessThanOrEqual(1 << 20);
      const [w, h] = canvases.at(-1)!;
      expect(w * h).toBeLessThanOrEqual(1 << 20);
      expect(w).toBeLessThanOrEqual(width);
      expect(h).toBeLessThanOrEqual(height);
      expect(Math.abs(h - w / ratio)).toBeLessThanOrEqual(1);
    }
  });

  function loaded(img: HTMLImageElement, width: number, height: number) {
    Object.defineProperties(img, {
      naturalWidth: { value: width },
      naturalHeight: { value: height },
    });
    img.dispatchEvent(new Event("load"));
    flushSync();
  }

  it("shares the first measurement with overlapping downloads after blob eviction", async () => {
    const content = sent("", [file("large.png", "image/png")]);
    const held = Promise.withResolvers<Uint8Array>();
    client.attachedPicture
      .mockResolvedValueOnce(new Uint8Array((1 << 20) + 1))
      .mockReturnValueOnce(held.promise);
    const first = show(content);
    await until(() =>
      expect(first.thumbs()[0].querySelector("img")).toBeTruthy(),
    );
    const second = show(content);
    await until(() => expect(client.attachedPicture).toHaveBeenCalledTimes(2));
    expect(second.thumbs()[0].querySelector("img")).toBeNull();
    loaded(first.thumbs()[0].querySelector("img")!, 1200, 500);
    const third = show(content);
    expect(third.thumbs()[0].style.width).toBe("240px");
    expect(third.thumbs()[0].style.aspectRatio).toBe("240 / 100");
    expect(third.thumbs()[0].querySelector("img")).toBeNull();
    held.resolve(new Uint8Array());
    await until(() =>
      expect(third.thumbs()[0].querySelector("img")).toBeTruthy(),
    );
    expect(client.attachedPicture).toHaveBeenCalledTimes(2);
  });

  it.each([forgetThumbnails, endPictureSession])(
    "reserves the size after dropping a large blob until %s",
    async (clear) => {
      const fileView = file("large.png", "image/png");
      const content = sent("", [fileView]);
      const held = Promise.withResolvers<Uint8Array>();
      client.attachedPicture
        .mockResolvedValueOnce(new Uint8Array((1 << 20) + 1))
        .mockReturnValueOnce(held.promise);
      const first = show(content);
      await until(() =>
        expect(first.thumbs()[0].querySelector("img")).toBeTruthy(),
      );
      loaded(first.thumbs()[0].querySelector("img")!, 1200, 500);
      first.leave();
      const back = show(content);
      expect(back.thumbs()[0].style.width).toBe("240px");
      expect(back.thumbs()[0].style.aspectRatio).toBe("240 / 100");
      await until(() =>
        expect(client.attachedPicture).toHaveBeenCalledTimes(2),
      );
      expect(back.thumbs()[0].querySelector("img")).toBeNull();
      held.resolve(new Uint8Array());
      await until(() =>
        expect(back.thumbs()[0].querySelector("img")).toBeTruthy(),
      );
      clear();
      loaded(back.thumbs()[0].querySelector("img")!, 1200, 500);
      back.leave();
      const fresh = show(content);
      expect(fresh.thumbs()[0].style.aspectRatio).toBe("");
    },
  );

  it.each([
    [1600, 240, 240, 36],
    [320, 640, 120, 240],
  ])(
    "uses upright %ix%i dimensions immediately on remount",
    async (width, height, w, h) => {
      const content = sent("", [file("alone.jpg", "image/jpeg")]);
      const shown = show(content);
      await until(() =>
        expect(shown.thumbs()[0].querySelector("img")).toBeTruthy(),
      );
      loaded(shown.thumbs()[0].querySelector("img")!, width, height);
      const check = (button: HTMLButtonElement) => {
        expect(button.style.width).toBe(`${w}px`);
        expect(button.style.aspectRatio).toBe(`${w} / ${h}`);
      };
      check(shown.thumbs()[0]);
      shown.leave();
      check(show(content).thumbs()[0]);
      expect(client.attachedPicture).toHaveBeenCalledTimes(1);
    },
  );

  it("are chips if the browser can't draw them", async () => {
    const beach = file("beach.png", "image/png");
    const { thumbs, chips } = show(sent("", [beach]));
    let img: Element | null | undefined;
    await until(() => {
      flushSync();
      img = thumbs()[0]?.querySelector("img");
      expect(img).toBeTruthy();
    });
    img!.dispatchEvent(new Event("error"));
    flushSync();
    expect(chips()).toEqual(["beach.png 180 KB"]);
  });

  it("reserves a local picture's upright size before its message draws", () => {
    const photo = file("tall.jpg", "image/jpeg");
    const making = Promise.resolve(new Blob());
    keepThumbnail(photo, making);
    const img = document.createElement("img");
    Object.defineProperties(img, {
      naturalWidth: { value: 320 },
      naturalHeight: { value: 640 },
    });
    measured(making, img);
    const shown = show({
      kind: "pending_send",
      text: "",
      shown: [],
      attachments: [photo],
      continues: false,
    });
    expect(shown.thumbs()[0].style.width).toBe("120px");
    expect(shown.thumbs()[0].style.aspectRatio).toBe("120 / 240");
    expect(client.attachedPicture).not.toHaveBeenCalled();
  });

  it("show while the message is sent from the thumbnails made here", async () => {
    const beach = file("beach.png", "image/png");
    const making = Promise.withResolvers<Blob>();
    keepThumbnail(beach, making.promise);
    const { thumbs } = show({
      kind: "pending_send",
      text: "",
      shown: [],
      attachments: [beach],
      continues: false,
    });
    making.resolve(new Blob(["made here"]));
    await until(() => {
      flushSync();
      expect(thumbs()[0].querySelector("img")).not.toBeNull();
    });
    expect(await shows(thumbs()[0].querySelector("img"))).toBe("made here");
    expect(client.attachedPicture).not.toHaveBeenCalled();
  });
});

describe("the viewer", () => {
  /** A message of two pictures, with the viewer opened on the first. */
  async function opened() {
    const files = [file("one.png", "image/png"), file("two.jpg", "image/jpeg")];
    const shown = show(sent("", files));
    shown.thumbs()[0].click();
    flushSync();
    const dialog = document.querySelector("dialog")!;
    const title = () => words(dialog.querySelector("h2"));
    const count = () => words(dialog.querySelector(".count"));
    const picture = () => dialog.querySelector(".stage img");
    await until(() => {
      flushSync();
      expect(picture()).not.toBeNull();
    });
    return { ...shown, files, dialog, title, count, picture };
  }

  const press = (dialog: HTMLDialogElement, key: string) => {
    dialog.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    flushSync();
  };

  function messages(target: HTMLElement) {
    const region = document.body.appendChild(document.createElement("section"));
    region.setAttribute("aria-label", "Messages");
    region.tabIndex = -1;
    region.appendChild(target);
    return region;
  }

  it("never hands a pending viewer to a matching user node on a different key", async () => {
    const files = ["a.png", "b.png", "c.png"].map((name) =>
      file(name, "image/png"),
    );
    const pending = show(
      {
        kind: "pending_send",
        text: "",
        shown: [],
        attachments: files,
        continues: false,
      },
      "send:1",
    );
    const region = messages(pending.target);
    pending.thumbs()[1].click();
    flushSync();
    const dialog = document.querySelector("dialog")!;
    pending.leave();
    viewerBlocks([{ key: "old", at: null, content: sent("", files) }]);
    const other = show(sent("", files), "old");
    await until(() =>
      expect(other.target.querySelectorAll(".thumb img")).toHaveLength(3),
    );
    other.thumbs()[0].querySelector("img")!.dispatchEvent(new Event("error"));
    flushSync();
    expect(dialog.isConnected && dialog.open).toBe(true);
    expect(words(dialog.querySelector(".count"))).toBe("2 of 3");
    press(dialog, "ArrowRight");
    expect(words(dialog.querySelector("h2"))).toBe("c.png");
    press(dialog, "Escape");
    expect(document.activeElement).toBe(region);
  });

  it("ignores a late rejection after the request leaves the chat", async () => {
    const held = Promise.withResolvers<Uint8Array>();
    client.attachedPicture.mockReturnValueOnce(held.promise);
    const files = [file("only.png", "image/png")];
    const shown = show(
      {
        kind: "pending_send",
        text: "",
        shown: [],
        attachments: files,
        continues: false,
      },
      "send:1",
    );
    const region = messages(shown.target);
    await until(() => expect(client.attachedPicture).toHaveBeenCalledTimes(1));
    shown.thumbs()[0].click();
    flushSync();
    const dialog = document.querySelector("dialog")!;
    shown.leave();
    viewerBlocks([{ key: "new", at: null, content: sent("", files) }]);
    held.reject(new Error("offline"));
    await thumbnail(file("next.png", "image/png"));
    flushSync();
    expect(dialog.isConnected && dialog.open).toBe(true);
    press(dialog, "Escape");
    expect(document.activeElement).toBe(region);
  });

  it("returns to Messages if a detached row loses its last picture", async () => {
    const pending = Promise.withResolvers<Uint8Array>();
    client.attachedPicture.mockReturnValueOnce(pending.promise);
    const shown = show(sent("", [file("only.png", "image/png")]));
    const region = messages(shown.target);
    await until(() => expect(client.attachedPicture).toHaveBeenCalledTimes(1));
    shown.thumbs()[0].click();
    flushSync();
    shown.leave();
    pending.reject(new Error("unavailable"));
    await until(() => expect(document.activeElement).toBe(region));
    expect(document.querySelector("dialog")).toBeNull();
  });

  it.each([1, 2])(
    "restores a detached failure exactly once after opening picture %i",
    async (start) => {
      const files = ["a.png", "b.png", "c.png"].map((name) =>
        file(name, "image/png"),
      );
      const pending = Promise.withResolvers<Uint8Array>();
      client.attachedPicture
        .mockImplementationOnce(async () => new Uint8Array())
        .mockReturnValueOnce(pending.promise);
      const content = sent("", files);
      const shown = show(content);
      await until(() =>
        expect(client.attachedPicture).toHaveBeenCalledWith(files[1]),
      );
      shown.thumbs()[start].click();
      flushSync();
      const dialog = document.querySelector("dialog")!;
      const count = () => words(dialog.querySelector(".count"));
      shown.leave();
      pending.reject(new Error("offline"));
      await until(() => expect(count()).toBe("2 of 2"));
      const back = show(content);
      await until(() =>
        expect(back.target.querySelectorAll(".thumb img")).toHaveLength(3),
      );
      expect(count()).toBe("2 of 2");
      const retry = back.thumbs()[1].querySelector("img")!;
      retry.dispatchEvent(new Event("load"));
      flushSync();
      expect(count()).toBe("3 of 3");
      expect(words(dialog.querySelector("h2"))).toBe("c.png");
      press(dialog, "ArrowLeft");
      expect(words(dialog.querySelector("h2"))).toBe("b.png");
      press(dialog, "Escape");
      expect(document.activeElement).toBe(back.thumbs()[1]);
    },
  );

  it("releases completed originals and ignores downloads after a move", async () => {
    const { dialog, picture, target } = await opened();
    await until(() =>
      expect(target.querySelectorAll(".thumb img")).toHaveLength(2),
    );
    const later = Promise.withResolvers<Uint8Array>();
    client.attachedPicture.mockClear().mockReturnValueOnce(later.promise);
    press(dialog, "ArrowRight");
    await until(() => expect(client.attachedPicture).toHaveBeenCalledTimes(1));
    press(dialog, "ArrowLeft");
    await until(async () => expect(await shows(picture())).toBe("one.png"));
    // Revisit the slow picture while it is still downloading.
    press(dialog, "ArrowRight");
    press(dialog, "ArrowLeft");
    await until(async () => expect(await shows(picture())).toBe("one.png"));
    later.resolve(new TextEncoder().encode("stale"));
    await tick();
    await tick();
    expect(await shows(picture())).toBe("one.png");
    expect(client.attachedPicture).toHaveBeenCalledTimes(3);
  });

  it("disables download when the original could not be fetched", async () => {
    const { dialog, target } = await opened();
    await until(() =>
      expect(target.querySelectorAll(".thumb img")).toHaveLength(2),
    );
    client.attachedPicture.mockRejectedValueOnce(new Error("offline"));
    press(dialog, "ArrowRight");
    await until(() =>
      expect(words(dialog.querySelector(".stage"))).toBe(
        "This picture couldn't be downloaded.",
      ),
    );
    expect(
      dialog.querySelector<HTMLButtonElement>("[aria-label='Download two.jpg']")
        ?.disabled,
    ).toBe(true);
  });

  it("opens on a thumbnail, titled with its name, the whole picture in it", async () => {
    const { dialog, title, count, picture } = await opened();
    expect(dialog.open).toBe(true);
    expect(dialog.getAttribute("aria-labelledby")).toBe(
      dialog.querySelector("h2")?.id,
    );
    expect(title()).toBe("one.png");
    expect(count()).toBe("1 of 2");
    expect(await shows(picture())).toBe("one.png");
    // No print, edit or new window: download and close alone, and the
    // side buttons that move.
    const labels = [...dialog.querySelectorAll("button")].map((b) =>
      b.getAttribute("aria-label"),
    );
    expect(labels).toEqual([
      "Download one.png",
      "Close",
      "Previous picture",
      "Next picture",
    ]);
  });

  it("moves by the arrow keys, and closes on Escape, focus back on the thumbnail", async () => {
    const { dialog, title, count, picture, thumbs } = await opened();
    press(dialog, "ArrowRight");
    expect(title()).toBe("two.jpg");
    expect(count()).toBe("2 of 2");
    await until(async () => expect(await shows(picture())).toBe("two.jpg"));
    // Past the last, it stays.
    press(dialog, "ArrowRight");
    expect(count()).toBe("2 of 2");

    press(dialog, "Escape");
    expect(dialog.isConnected).toBe(false);
    expect(document.activeElement).toBe(thumbs()[1]);
  });

  it("moves by a swipe, downloads the picture shown, and closes on Close", async () => {
    const { dialog, title, thumbs, picture } = await opened();
    const stage = dialog.querySelector(".stage")!;
    const pointer = (type: string, clientX: number) =>
      stage.dispatchEvent(new PointerEvent(type, { clientX, bubbles: true }));
    pointer("pointerdown", 300);
    pointer("pointerup", 100);
    flushSync();
    expect(title()).toBe("two.jpg");
    pointer("pointerdown", 100);
    pointer("pointerup", 300);
    flushSync();
    expect(title()).toBe("one.png");
    await until(async () => expect(await shows(picture())).toBe("one.png"));

    const download = dialog.querySelector<HTMLButtonElement>(
      "button[aria-label='Download one.png']",
    )!;
    download.click();
    expect(saved.map(([name]) => name)).toEqual(["one.png"]);

    dialog
      .querySelector<HTMLButtonElement>("button[aria-label='Close']")!
      .click();
    flushSync();
    expect(dialog.isConnected).toBe(false);
    expect(document.activeElement).toBe(thumbs()[0]);
  });

  /**
   * Lays out the picture shown at the top left, `width` wide while fitted, as
   * happy-dom can't.
   */
  const laidOut = (img: Element | null, width: number) => {
    const shown = img as HTMLElement;
    shown.getBoundingClientRect = () => {
      const now = Number.parseFloat(shown.style.width) || width;
      return new DOMRect(0, 0, now, now);
    };
  };

  it("zooms on a double click, where a swipe pans, until another or a move", async () => {
    const { dialog, title, picture } = await opened();
    const stage = dialog.querySelector(".stage")!;
    const zoomed = () => stage.classList.contains("zoomed");
    const dblclick = async () => {
      laidOut(picture(), 300);
      picture()!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      await tick();
    };
    await dblclick();
    expect(zoomed()).toBe(true);
    for (const [type, clientX] of [
      ["pointerdown", 300],
      ["pointerup", 100],
    ] as const) {
      stage.dispatchEvent(new PointerEvent(type, { clientX, bubbles: true }));
    }
    flushSync();
    expect(title()).toBe("one.png");
    await dblclick();
    expect(zoomed()).toBe(false);

    await dblclick();
    press(dialog, "ArrowRight");
    expect(title()).toBe("two.jpg");
    expect(zoomed()).toBe(false);
  });

  it("zooms by a pinch, as far as four times, and fits again", async () => {
    const { dialog, picture } = await opened();
    const stage = dialog.querySelector(".stage")!;
    const width = () => (picture() as HTMLElement).style.width;
    const pointer = (type: string, pointerId: number, clientX: number) =>
      stage.dispatchEvent(
        new PointerEvent(type, {
          pointerId,
          clientX,
          buttons: 1,
          bubbles: true,
        }),
      );
    laidOut(picture(), 300);
    const scrolls = vi.spyOn(stage, "scrollBy");
    pointer("pointerdown", 1, 100);
    pointer("pointerdown", 2, 200);
    // Twice as far apart, twice as wide.
    pointer("pointermove", 2, 300);
    await tick();
    expect(width()).toBe("600px");
    // The point that was between them, halfway across, is again.
    expect(scrolls).toHaveBeenLastCalledWith(100, 0);
    pointer("pointermove", 2, 2100);
    await tick();
    expect(width()).toBe("1200px");
    // Closer than they began, it fits.
    pointer("pointermove", 2, 150);
    await tick();
    expect(stage.classList.contains("zoomed")).toBe(false);
    pointer("pointerup", 2, 150);
    pointer("pointerup", 1, 100);
    flushSync();
    expect(words(dialog.querySelector("h2"))).toBe("one.png");
  });

  it("names a picture that has no name for its type, and saves it so", async () => {
    const unnamed: AttachmentView = { ...file("", "image/jpeg"), name: null };
    client.attachedPicture.mockResolvedValue(new TextEncoder().encode("p"));
    const shown = show(sent("", [unnamed]));
    shown.thumbs()[0].click();
    flushSync();
    const dialog = document.querySelector("dialog")!;
    expect(words(dialog.querySelector("h2"))).toBe("picture.jpg");
    const save = dialog.querySelector<HTMLButtonElement>(
      "button[aria-label='Download picture.jpg']",
    )!;
    await until(() => {
      flushSync();
      expect(save.disabled).toBe(false);
    });
    save.click();
    expect(saved.map(([name]) => name)).toEqual(["picture.jpg"]);
  });

  it("counts and moves among only the pictures drawn", async () => {
    client.attachedPicture.mockImplementation(async (file: AttachmentView) => {
      if (file.name === "two.png") throw { message: "Not a picture" };
      return new TextEncoder().encode(file.name ?? "");
    });
    const names = ["one.png", "two.png", "three.png"];
    const shown = show(
      sent(
        "",
        names.map((n) => file(n, "image/png")),
      ),
    );
    await until(() => {
      flushSync();
      expect(shown.chips()).toEqual(["two.png 180 KB"]);
    });
    shown.thumbs()[1].click();
    flushSync();
    const dialog = document.querySelector("dialog")!;
    expect(words(dialog.querySelector("h2"))).toBe("three.png");
    expect(words(dialog.querySelector(".count"))).toBe("2 of 2");
    press(dialog, "ArrowLeft");
    expect(words(dialog.querySelector("h2"))).toBe("one.png");
    press(dialog, "Escape");
    expect(document.activeElement).toBe(shown.thumbs()[0]);
  });

  it.each([
    { at: 0, leave: false },
    { at: 2, leave: false },
    { at: 0, leave: true },
    { at: 2, leave: true },
  ])(
    "keeps picture $at as a pending thumbnail fails (row removed: $leave)",
    async ({ at, leave }) => {
      const names = ["one.png", "two.png", "three.png"];
      const pending = Promise.withResolvers<Uint8Array>();
      client.attachedPicture.mockImplementation(async (file: AttachmentView) =>
        file.name === "two.png"
          ? pending.promise
          : new TextEncoder().encode(file.name ?? ""),
      );
      const shown = show(
        sent(
          "",
          names.map((n) => file(n, "image/png")),
        ),
      );
      const selected = shown.thumbs()[at];
      selected.click();
      flushSync();
      const dialog = document.querySelector("dialog")!;
      expect(words(dialog.querySelector(".count"))).toBe(`${at + 1} of 3`);
      await until(() =>
        expect(client.attachedPicture).toHaveBeenCalledWith(
          expect.objectContaining({ name: "two.png" }),
        ),
      );
      if (leave) shown.leave();
      pending.reject(new Error("No picture"));
      await until(() => {
        flushSync();
        expect(words(dialog.querySelector(".count"))).toBe(
          at ? "2 of 2" : "1 of 2",
        );
      });
      expect(words(dialog.querySelector("h2"))).toBe(names[at]);
      press(dialog, at ? "ArrowLeft" : "ArrowRight");
      expect(words(dialog.querySelector("h2"))).toBe(names[2 - at]);
      press(dialog, "Escape");
      expect(dialog.isConnected).toBe(false);
      if (!leave)
        expect(document.activeElement).toBe(shown.thumbs()[at ? 0 : 1]);
      const requests = client.attachedPicture.mock.calls.filter(
        ([file]) => file.name === "two.png",
      );
      expect(requests).toHaveLength(1);
    },
  );

  it("moves past a late decode failure and returns to the opening chip if all fail", async () => {
    const { dialog, thumbs, title, target } = await opened();
    await until(() =>
      expect(target.querySelectorAll(".thumb img")).toHaveLength(2),
    );
    thumbs()[0].querySelector("img")!.dispatchEvent(new Event("error"));
    flushSync();
    expect(title()).toBe("two.jpg");
    expect(dialog.querySelector(".count")).toBeNull();
    expect(dialog.querySelector(".next")).toBeNull();
    thumbs()[0].querySelector("img")!.dispatchEvent(new Event("error"));
    flushSync();
    expect(dialog.isConnected).toBe(false);
    expect(document.activeElement).toBe(target.querySelector(".chip button"));
  });

  it("keeps the download when only the viewer image fails", async () => {
    const { dialog, picture } = await opened();
    picture()!.dispatchEvent(new Event("error"));
    flushSync();
    expect(words(dialog.querySelector(".stage"))).toBe(
      "This picture can't be shown.",
    );
    dialog
      .querySelector<HTMLButtonElement>("[aria-label='Download one.png']")!
      .click();
    expect(saved[0][0]).toBe("one.png");
    expect(await (saved[0][1] as Blob).text()).toBe("one.png");
  });
});

describe("the composer's pictures", () => {
  function composer() {
    const shown = render(Composer, { chat: null });
    const tiles = () => [...shown.target.querySelectorAll(".tile")];
    const chips = () => [...shown.target.querySelectorAll(".chip")].map(words);
    return { ...shown, tiles, chips };
  }

  it("are tiles with their remove buttons, and other files chips", async () => {
    client.attach.mockImplementation(async (name: string, type: string) =>
      file(name, type),
    );
    const { tiles, chips } = composer();
    const photo = new File(["photo"], "photo.jpg", { type: "image/jpeg" });
    const notes = new File(["notes"], "notes.txt", { type: "text/plain" });
    await draftOf(null).attach([photo, notes]);
    flushSync();
    expect(tiles()).toHaveLength(1);
    await until(() => {
      flushSync();
      expect(tiles()[0].querySelector("img")).not.toBeNull();
    });
    expect(await shows(tiles()[0].querySelector("img"))).toBe("photo");
    await until(() => {
      flushSync();
      expect(chips()).toEqual(["notes.txt 5 bytes"]);
    });

    tiles()[0]
      .querySelector<HTMLButtonElement>(
        "button[aria-label='Remove photo.jpg']",
      )!
      .click();
    flushSync();
    expect(tiles()).toHaveLength(0);
    expect(draftOf(null).files.map((f) => f.name)).toEqual(["notes.txt"]);
  });

  it("are chips if the browser can't draw them", async () => {
    client.attach.mockImplementation(async (name: string, type: string) =>
      file(name, type),
    );
    const { tiles, chips } = composer();
    const photo = new File(["photo"], "photo.jpg", { type: "image/jpeg" });
    await draftOf(null).attach([photo]);
    let img: Element | null | undefined;
    await until(() => {
      flushSync();
      img = tiles()[0]?.querySelector("img");
      expect(img).toBeTruthy();
    });
    img!.dispatchEvent(new Event("error"));
    await until(() => {
      flushSync();
      expect(chips()).toEqual(["photo.jpg 5 bytes"]);
    });
    expect(tiles()).toHaveLength(0);
  });

  it("are chips if the core's check refuses them", async () => {
    client.attach.mockImplementation(async (name: string, type: string) =>
      file(name, type),
    );
    const { tiles, chips } = composer();
    const odd = new File(["refused"], "odd.png", { type: "image/png" });
    await draftOf(null).attach([odd]);
    await until(() => {
      flushSync();
      expect(chips()).toEqual(["odd.png 7 bytes"]);
    });
    expect(tiles()).toHaveLength(0);
  });
});
