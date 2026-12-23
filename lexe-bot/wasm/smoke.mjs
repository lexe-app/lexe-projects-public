// `just wasm-smoke` checks the module built by `just wasm-build`. From Node,
// it uses the fake client to run one chat and to upload and download a file.

import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const dir = resolve(process.argv[2]);
const bindings = pathToFileURL(join(dir, "lexe_bot_wasm.js")).href;
const { initSync, Client, maxAttachmentBytes } = await import(bindings);
initSync({ module: readFileSync(join(dir, "lexe_bot_wasm_bg.wasm")) });

// Keep the latest update for each view and the blocks for the open chat.
const views = { blocks: new Map() };
const waiters = [];
const client = Client.fakeForTests("signed_in");
client.subscribe((update) => {
  if (update.kind === "blocks") {
    if (update.keys) {
      const blocks = new Map();
      for (const key of update.keys) blocks.set(key, views.blocks.get(key));
      views.blocks = blocks;
    }
    for (const block of update.blocks) views.blocks.set(block.key, block);
  } else {
    views[update.kind] = update;
  }
  for (const waiter of waiters.splice(0)) waiter();
});

/** Check `found()` now and after each update until it returns a truthy value. */
function until(what, found, ms = 30_000) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error(`Timed out waiting for ${what}`)),
      ms,
    );
    const check = () => {
      const value = found();
      if (value) {
        clearTimeout(timer);
        resolve(value);
      } else {
        waiters.push(check);
      }
    };
    check();
  });
}

const blocks = () => [...views.blocks.values()];
const text = (markdown) => JSON.stringify(markdown);

await until("session", () => views.session?.session.kind === "ready");
console.log(
  "Signed in. Chats:",
  views.chats.chats.map((c) => c.title),
);

client.dispatch({ kind: "send", chat: null, text: "Look at my notes" });
const chat = await until("chat", () => views.chat?.chat);
console.log("Opened", chat.id, chat.pending ? "(pending)" : "");

const approval = await until("approval", () =>
  blocks().find(
    (b) => b.content.kind === "approval" && b.content.state.kind === "asked",
  ),
);
console.log("Approval requested for", approval.content.name);
client.dispatch({
  kind: "approve",
  chat: chat.id,
  call: approval.content.call,
  allow: true,
});

await until("reply", () =>
  blocks().find(
    (b) =>
      b.content.kind === "assistant" &&
      !b.content.streaming &&
      text(b.content.markdown).includes("Saved"),
  ),
);
await until("idle", () => views.chat?.chat?.run === "idle");
const kinds = blocks().map((b) => b.content.kind);
console.log("Chat:", kinds.join(", "));

// Send and receive the largest supported file as bytes. Sealing the file
// blocks this thread, just as it blocks the main thread in the browser.
const data = new Uint8Array(maxAttachmentBytes()).fill(7);
const sealing = performance.now();
const file = await client.attach("large.bin", "", data);
const ms = Math.round(performance.now() - sealing);
console.log(`Attached ${file.size} bytes in ${ms} ms`);
const opened = await client.download(file.hash);
if (opened.length !== data.length || opened.some((byte) => byte !== 7)) {
  throw new Error("The download differs from the upload");
}
console.log("Done");
process.exit(0);
