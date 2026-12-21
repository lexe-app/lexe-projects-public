import { afterEach, describe, expect, it, vi } from "vitest";
import type { AttachmentView } from "../../wasm/lexe_bot_wasm.js";

/** The client's attach, as each test answers it. */
const client = { attach: vi.fn() };
vi.mock("../lib/views.svelte", () => ({ connected: async () => client }));
vi.mock("../../wasm/lexe_bot_wasm.js", () => ({
  maxAttachments: () => 10,
  maxAttachmentBytes: () => 33_030_140,
}));

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 5_000, interval: 5 });

/**
 * A new chat's draft, from a module of its own, so that no upload waits on
 * another test's.
 */
async function newDraft() {
  vi.resetModules();
  const { draftOf } = await import("./drafts.svelte");
  return draftOf(null);
}

/** What `attach` gives for `name`. */
const attached = (name: string): AttachmentView => ({
  hash: `hash-of-${name}`,
  name,
  media_type: "text/plain",
  size: 5,
});

/** An answer to one call of `attach`, which the test gives when it likes. */
function answerLater() {
  const answer = Promise.withResolvers<AttachmentView>();
  client.attach.mockImplementationOnce(() => answer.promise);
  return answer;
}

afterEach(() => {
  vi.resetAllMocks();
});

describe("a draft's files", () => {
  it("upload one at a time, each read as its turn comes", async () => {
    const draft = await newDraft();
    const first = answerLater();
    const second = answerLater();
    const one = new File(["one"], "one.txt", { type: "text/plain" });
    const two = new File(["two"], "two.txt", { type: "text/plain" });
    const read = vi.spyOn(two, "arrayBuffer");
    expect(await draft.attach([one, two])).toEqual([]);

    await until(() => expect(client.attach).toHaveBeenCalledTimes(1));
    expect(client.attach).toHaveBeenCalledWith(
      "one.txt",
      "text/plain",
      new TextEncoder().encode("one"),
    );
    expect(read).not.toHaveBeenCalled();
    expect(draft.files.map((file) => file.state.kind)).toEqual([
      "uploading",
      "uploading",
    ]);
    expect(draft.sendable).toBe(false);

    first.resolve(attached("one.txt"));
    await until(() => expect(client.attach).toHaveBeenCalledTimes(2));
    expect(draft.files[0].state).toEqual({
      kind: "attached",
      attachment: attached("one.txt"),
    });
    expect(draft.sendable).toBe(false);

    // With no text, the files alone are a message.
    second.resolve(attached("two.txt"));
    await until(() => expect(draft.sendable).toBe(true));
    expect(draft.attachments).toEqual([
      attached("one.txt"),
      attached("two.txt"),
    ]);
  });

  it("skip a file removed before its turn", async () => {
    const draft = await newDraft();
    const first = answerLater();
    await draft.attach([
      new File(["one"], "one.txt"),
      new File(["two"], "two.txt"),
    ]);
    await until(() => expect(client.attach).toHaveBeenCalledTimes(1));
    draft.remove(draft.files[1].id);

    first.resolve(attached("one.txt"));
    await until(() => expect(draft.sendable).toBe(true));
    expect(draft.files.map((file) => file.name)).toEqual(["one.txt"]);
    expect(client.attach).toHaveBeenCalledTimes(1);
  });

  it("say why one failed, hold Send, and try it again", async () => {
    const draft = await newDraft();
    const why = "This account's storage for files is full.";
    client.attach.mockRejectedValueOnce({ kind: "storage_full", message: why });
    draft.text = "Here it is";
    await draft.attach([new File(["one"], "one.txt")]);
    await until(() =>
      expect(draft.files[0].state).toEqual({ kind: "failed", why }),
    );
    expect(draft.sendable).toBe(false);

    client.attach.mockResolvedValueOnce(attached("one.txt"));
    draft.retry(draft.files[0].id);
    expect(draft.files[0].state.kind).toBe("uploading");
    await until(() => expect(draft.sendable).toBe(true));
    expect(client.attach).toHaveBeenCalledTimes(2);

    // Removed instead, it leaves the text alone to send.
    draft.remove(draft.files[0].id);
    expect(draft.sendable).toBe(true);
    expect(draft.attachments).toEqual([]);
  });

  it("refuse a file over the limit and an eleventh, by name", async () => {
    const draft = await newDraft();
    client.attach.mockImplementation(async (name: string) => attached(name));
    const big = new File([], "report.zip");
    Object.defineProperty(big, "size", { value: 33_030_141 });
    const ten = Array.from({ length: 10 }, (_, i) => new File([], `${i}.txt`));
    const refused = await draft.attach([
      big,
      ...ten,
      new File([], "eleven.txt"),
    ]);
    expect(refused).toEqual([
      "report.zip is over 33 MB.",
      "A message can have at most 10 files, so eleven.txt isn't attached.",
    ]);
    expect(draft.files).toHaveLength(10);
    // The uploads end before the next test resets the mock.
    await until(() => expect(draft.sendable).toBe(true));
  });

  it("come back attached with a rewound message", async () => {
    const draft = await newDraft();
    draft.fill("Look at this", [attached("one.txt")]);
    expect(draft.text).toBe("Look at this");
    expect(draft.files).toMatchObject([
      { name: "one.txt", size: 5, file: null, state: { kind: "attached" } },
    ]);
    expect(draft.attachments).toEqual([attached("one.txt")]);
    draft.clear();
    expect(draft.empty).toBe(true);
  });
});

describe("a deleted chat's draft", () => {
  it("goes, with its files, and only it", async () => {
    vi.resetModules();
    const { draftOf, forgetDraft } = await import("./drafts.svelte");
    const upload = answerLater();
    const draft = draftOf("a");
    draft.text = "Half a thought";
    await draft.attach([new File(["one"], "one.txt")]);
    draftOf("b").fill("Pack light", [attached("two.txt")]);
    await until(() => expect(client.attach).toHaveBeenCalledTimes(1));

    forgetDraft("a");
    expect(draft.empty).toBe(true);
    expect(draftOf("a")).not.toBe(draft);
    expect(draftOf("a").empty).toBe(true);
    expect(draftOf("b").text).toBe("Pack light");
    expect(draftOf("b").files).toHaveLength(1);

    // The upload under way ends, and doesn't bring its file back. The next
    // upload waits for it.
    upload.resolve(attached("one.txt"));
    client.attach.mockResolvedValueOnce(attached("three.txt"));
    await draftOf("b").attach([new File(["three"], "three.txt")]);
    await until(() => expect(draftOf("b").sendable).toBe(true));
    expect(draft.files).toEqual([]);
  });
});
