// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AttachmentView,
  Block,
  BlockContent,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";
import { shortName } from "./fileName";

const { client, sent, saved } = vi.hoisted(() => ({
  client: { download: vi.fn() },
  sent: [] as unknown[],
  saved: [] as [string, unknown][],
}));
vi.mock("../lib/views.svelte", () => ({
  connected: async () => client,
  dispatch: (intent: unknown) => sent.push(intent),
  onAccountGone: () => () => {},
  onChatGone: () => () => {},
  views: { chat: null, models: [], homes: [] },
}));
vi.mock("../files/download", () => ({
  download: (name: string, content: unknown) => saved.push([name, content]),
}));

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 5_000, interval: 5 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

const REPORT: AttachmentView = {
  hash: "a".repeat(64),
  name: "report.pdf",
  media_type: "application/pdf",
  size: 2_400_000,
};
const NOTES: AttachmentView = {
  hash: "b".repeat(64),
  name: "notes.txt",
  media_type: "text/plain",
  size: 180_000,
};

const user = (text: string, attachments: AttachmentView[]): BlockContent => ({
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

/** `content` as a chat's block, shown. */
function show(content: BlockContent, more: { running?: boolean } = {}) {
  const block: Block = { key: "k", at: null, content };
  const shown = render(BlockView, {
    block,
    chat: "c1",
    running: more.running ?? false,
    endsTurn: true,
    effectsAfter: () => [],
    effectsAfterMessage: () => [],
    turnMessage: content.kind === "turn_end" ? "n1" : null,
  });
  const chips = () =>
    [...shown.target.querySelectorAll(".files li")].map(words);
  const chip = (name: string) =>
    [...shown.target.querySelectorAll<HTMLElement>(".files button")].find(
      (button) => words(button)?.startsWith(name),
    )!;
  const labels = () =>
    [...shown.target.querySelectorAll("button")].map(
      (button) => button.getAttribute("aria-label") ?? words(button),
    );
  return { ...shown, chips, chip, labels };
}

beforeEach(() => {
  sent.length = 0;
  saved.length = 0;
  client.download.mockReset();
});

describe("a message's files", () => {
  it("show as chips under its text", () => {
    const { target, chips } = show(user("Look at these", [REPORT, NOTES]));
    expect(words(target.querySelector(".bubble"))).toBe("Look at these");
    expect(chips()).toEqual(["report.pdf 2.4 MB", "notes.txt 180 KB"]);
  });

  it("are the whole of a message of files alone", () => {
    const { target, chips, labels } = show(user("", [REPORT]));
    expect(target.querySelector(".bubble")).toBeNull();
    expect(chips()).toEqual(["report.pdf 2.4 MB"]);
    // Nothing to copy, but it can be edited to add words, or rewound.
    expect(labels()).not.toContain("Copy message");
    expect(labels()).toContain("Edit message");
  });

  it("show while the message is sent", () => {
    const pending: BlockContent = {
      kind: "pending_send",
      text: "",
      shown: [],
      attachments: [REPORT],
      continues: false,
    };
    const { target, chips } = show(pending);
    expect(target.querySelector(".bubble")).toBeNull();
    expect(chips()).toEqual(["report.pdf 2.4 MB"]);
    expect(words(target.querySelector(".status"))).toBe("Sending");
  });

  it("download on a click, saved as a file", async () => {
    const bytes = new Uint8Array([1, 2, 3]);
    const answer = Promise.withResolvers<Uint8Array>();
    client.download.mockReturnValueOnce(answer.promise);
    const { chip, chips } = show(user("", [REPORT]));
    chip("report.pdf").click();
    await until(() =>
      expect(client.download).toHaveBeenCalledWith(REPORT.hash),
    );
    flushSync();
    expect(chips()).toEqual(["Downloading report.pdf 2.4 MB"]);

    answer.resolve(bytes);
    await until(() => expect(saved).toEqual([["report.pdf", bytes]]));
    flushSync();
    expect(chips()).toEqual(["report.pdf 2.4 MB"]);
  });

  it("say why one didn't download, by its chip", async () => {
    client.download.mockRejectedValueOnce({
      kind: "other",
      message: "No such file",
    });
    const { chip, chips } = show(user("Here", [REPORT, NOTES]));
    chip("report.pdf").click();
    await until(() => {
      flushSync();
      expect(chips()).toEqual(["report.pdf No such file", "notes.txt 180 KB"]);
    });
    expect(saved).toEqual([]);

    // A click tries again.
    client.download.mockResolvedValueOnce(new Uint8Array([1]));
    chip("report.pdf").click();
    await until(() => expect(saved).toHaveLength(1));
    flushSync();
    expect(chips()[0]).toBe("report.pdf 2.4 MB");
  });

  it("stay with an edit, which may have no text", () => {
    const { target, chips, control } = show(user("Look", [REPORT]));
    const edit = target.querySelector<HTMLButtonElement>(
      "button[aria-label='Edit message']",
    )!;
    edit.click();
    flushSync();
    const box = target.querySelector("textarea")!;
    expect(box.value).toBe("Look");
    expect(chips()).toEqual(["report.pdf 2.4 MB"]);

    box.value = "";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    const send = control("Send") as HTMLButtonElement;
    expect(send.disabled).toBe(false);
  });
});

describe("a failed turn", () => {
  const failed: BlockContent = {
    kind: "turn_end",
    outcome: {
      kind: "failed",
      message: "Couldn't put report.pdf on the computer: its disk is full",
    },
    branches: null,
  };

  it("says why, and runs again from its message", async () => {
    const { target, click } = show(failed);
    expect(words(target.querySelector(".callout"))).toBe(
      "Couldn't put report.pdf on the computer: its disk is full Try again",
    );
    click("Try again");
    await until(() =>
      expect(sent).toEqual([{ kind: "regenerate", chat: "c1", node: "n1" }]),
    );
  });

  it("is offered while a turn runs, as the home stops the turn first", () => {
    const { control } = show(failed, { running: true });
    expect((control("Try again") as HTMLButtonElement).disabled).toBe(false);
  });
});

describe("a turn with no answer", () => {
  const empty: BlockContent = {
    kind: "turn_end",
    outcome: { kind: "no_answer" },
    branches: null,
  };

  it("says so, and runs again from its message", async () => {
    const { target, click } = show(empty);
    expect(words(target.querySelector(".callout"))).toBe(
      "No answer came back. Try again",
    );
    click("Try again");
    await until(() =>
      expect(sent).toEqual([{ kind: "regenerate", chat: "c1", node: "n1" }]),
    );
  });
});

describe("a chip's name", () => {
  it("is cut in the middle, keeping its extension", () => {
    expect(shortName("report.pdf")).toBe("report.pdf");
    expect(shortName("quarterly-report-for-the-quarter-ending-june.pdf")).toBe(
      "quarterly-report-fo…june.pdf",
    );
    expect(shortName("a-name-with-no-extension-that-runs-long")).toBe(
      "a-name-with-no-exte…uns-long",
    );
    expect([...shortName(`${"🙂".repeat(40)}.txt`)]).toHaveLength(28);
  });
});
