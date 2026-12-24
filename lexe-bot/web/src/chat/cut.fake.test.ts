// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { sizeMessageList } from "../test/list";

const until = (check: () => void, timeout = 20_000) =>
  vi.waitFor(check, { timeout, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

const NOTE =
  "The model reached its reply limit before it finished. " +
  "Its thinking counts toward that limit.";

sizeMessageList();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
});

/** The app on the fake's `scenario`, its chat called `title` open. */
async function start(scenario: FakeScenario, title: string) {
  vi.resetModules();
  const { views, dispatch } = await startFake(scenario);
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  const titled = () => views.chats.find((c) => c.title === title);
  await until(() => expect(titled()).toBeDefined());
  await until(() => expect(views.credits).not.toBeNull());
  const chat = titled()!.id;
  dispatch({ kind: "open_chat", chat });
  await until(() => expect(views.chat?.id).toBe(chat));
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");

  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(Main, {
    target,
    props: { route: { page: "chat", chat }, account: session.account },
  });
  unmountApp = () => unmount(app);
  flushSync();

  const note = () => target.querySelector(".block.turn_end");
  await until(() => expect(words(note())).toBe(`${NOTE} Continue`));
  return { views, target, chat, note };
}

type Shown = Awaited<ReturnType<typeof start>>;

/**
 * Checks that the note is no error and its one button is Continue, two clicks
 * on which send "Continue" once in its chat, which goes on past the note.
 */
async function goesOn({ views, chat, note }: Shown) {
  expect(note()?.querySelector(".callout")).toBeNull();
  const buttons = () => [...note()!.querySelectorAll("button")].map(words);
  expect(buttons()).toEqual(["Continue"]);

  // Two clicks in one tick, as a double click can land before the list
  // redraws.
  const chats = views.chats.length;
  const button = note()!.querySelector("button")!;
  button.click();
  button.click();
  const items = () => views.blocks.items;
  const end = () => items().findIndex((b) => b.content.kind === "turn_end");
  const replied = () =>
    items()
      .slice(end() + 1)
      .some(
        ({ content }) => content.kind === "assistant" && !content.streaming,
      );
  await until(() => expect(replied()).toBe(true));
  const sends = items().filter(
    ({ content }) =>
      (content.kind === "pending_send" || content.kind === "user") &&
      content.text === "Continue",
  );
  expect(sends.length).toBe(1);
  expect(views.blocks.chat).toBe(chat);
  expect(views.chats.length).toBe(chats);

  // The note stays, with no button.
  await until(() => expect(words(note())).toBe(NOTE));
  expect(buttons()).toEqual([]);
}

/** Whether `after` comes after `before` on the page. */
const follows = (before: Element | null, after: Element | null) =>
  !!before &&
  !!after &&
  !!(before.compareDocumentPosition(after) & Node.DOCUMENT_POSITION_FOLLOWING);

describe("a turn cut off at the model's limit, on the fake", () => {
  it("has its note under a thought alone, and offers no retry", {
    timeout: 60_000,
  }, async () => {
    const shown = await start("cut_thinking", "Launch plan page");
    const { target, note } = shown;
    expect(target.querySelector(".block.assistant")).toBeNull();
    const thought = target.querySelector(".block.reasoning");
    expect(follows(thought, note())).toBe(true);
    expect(words(target)).not.toContain("Try again");
    expect(words(target)).not.toContain("No answer came back.");
    await goesOn(shown);
  });

  it("has its note under the part of a reply that came", {
    timeout: 60_000,
  }, async () => {
    const shown = await start("cut_answer", "Launch plan summary");
    const reply = shown.target.querySelector(".block.assistant");
    expect(follows(reply, shown.note())).toBe(true);
    await goesOn(shown);
  });

  it("has its note under its folded steps", {
    timeout: 60_000,
  }, async () => {
    const shown = await start("cut_after_calls", "Launch notes");
    const { target, note } = shown;
    const steps = target.querySelector(".steps .disclosure");
    expect(words(steps)).toMatch(/^1 step\b/);
    expect(target.querySelector(".block.tool_call")).toBeNull();
    expect(follows(steps, note())).toBe(true);
    await goesOn(shown);
  });
});
