import { expect, it, vi } from "vitest";
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { wasm } from "../test/fake";

// A file with one full user item and the ack for its request. The
// recorder's writer is deliberately absent from the web client.
function tape(kind: number, records: [number, unknown][]) {
  const bytes = [...new TextEncoder().encode("LBDT"), 0, 1, 0, 0, kind];
  for (const [tag, record] of records) {
    const data = new TextEncoder().encode(JSON.stringify(record));
    const header = new DataView(new ArrayBuffer(9));
    header.setUint8(4, tag);
    header.setUint32(5, data.length);
    bytes.push(...new Uint8Array(header.buffer), ...data);
  }
  return new Uint8Array(bytes);
}

it("plays a finished chat through its first item in WASM", async () => {
  const base = "http://127.0.0.1/tapes";
  const story = { slug: "local", title: "A story", chat: "chat" };
  const chat = "01".repeat(16);
  const home = "02".repeat(16);
  const node = "03".repeat(16);
  const re = { writer: "04".repeat(16), n: 8 };
  const text = "Find the red pencil.";
  const request = {
    kind: "new_chat",
    chat,
    text,
    attachments: [],
    model: null,
  };
  const payload = {
    kind: "user",
    text,
    author: re.writer,
    from: re,
    attachments: [],
  };
  const fromHome = (n: number, body: unknown) => ({
    role: "home",
    id: { writer: home, n },
    body,
  });
  const files = new Map([
    [
      "chat",
      tape(1, [
        [
          0,
          {
            slug: story.slug,
            title: story.title,
            recorded_ms: 500,
            played_ms: 500,
            desktop: { pixel_format: Array(16).fill(0), encodings: [] },
            steps: [{ desktop: ["screen"], pictures: null }],
          },
        ],
        [3, { index: 1 }],
        [
          1,
          {
            role: "device",
            id: re,
            body: { kind: "request", home, chat: null, request, run: null },
          },
        ],
        [
          1,
          fromHome(1, {
            kind: "chat",
            home,
            chat,
            title: text,
            model: null,
            level: null,
            re: null,
          }),
        ],
        [
          1,
          fromHome(2, {
            kind: "node",
            id: node,
            chat,
            parent: null,
            at: 10,
            re: null,
            payload,
            harness: null,
          }),
        ],
        [2, { kind: "item", chat, node }],
        [1, fromHome(3, { kind: "ack", re, outcome: { kind: "done" } })],
      ]),
    ],
    ["screen", tape(2, [[0, { connection: 1, step: 1 }]])],
  ]);
  const calls: string[] = [];
  vi.stubGlobal("fetch", async (request: Request) => {
    calls.push(request.url);
    const name = request.url.split("/").pop() ?? "";
    return new Response(files.get(name));
  });
  const bindings = await import("../../wasm/lexe_bot_wasm.js");
  bindings.initSync({ module: wasm });
  const client = bindings.Client.demo(base, JSON.stringify([story]));
  const items: BlockContent[] = [];
  const sub = client.subscribe((update) => {
    if (update.kind === "blocks")
      items.push(...update.blocks.map((b) => b.content));
  });
  try {
    await vi.waitFor(() => {
      expect(items).toContainEqual(
        expect.objectContaining({ kind: "user", mine: true, text, node }),
      );
      expect(calls).toEqual([`${base}/local/chat`, `${base}/local/screen`]);
    });
    client.demoAction("pause");
    client.demoAction("resume");
  } finally {
    sub.close();
    sub.free();
    client.free();
    vi.unstubAllGlobals();
  }
});
