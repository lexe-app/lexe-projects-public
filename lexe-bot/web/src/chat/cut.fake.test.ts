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
  const bubbles = () => [...target.querySelectorAll(".bubble")].map(words);
  // Each message that shows as the user's, for however short a time.
  const said = new Set<string | undefined>();
  const watch = new MutationObserver(() => {
    for (const bubble of bubbles()) said.add(bubble);
  });
  watch.observe(target, { childList: true, subtree: true });
  const app = mount(Main, {
    target,
    props: { route: { page: "chat", chat }, account: session.account },
  });
  unmountApp = () => {
    watch.disconnect();
    unmount(app);
  };
  flushSync();

  const all = (selector: string) => [...target.querySelectorAll(selector)];
  const notes = () => all(".block.turn_end");
  await until(() => expect(notes().length).toBeGreaterThan(0));
  await until(() => expect(bubbles().length).toBe(1));
  /** No bubble but the chat's first message has shown. */
  const noBubble = () => {
    flushSync();
    expect(bubbles().length).toBe(1);
    expect([...said]).not.toContain("Continue");
  };
  return { views, target, chat, all, notes, noBubble };
}

type Shown = Awaited<ReturnType<typeof start>>;

/** A cost control or the estimate after opening its steps. */
const COST = /^(Reply cost$|About [\d,]+ credits\b)/;
/** Where each cut turn's cost shows. */
const WITH_NOTE = ".block.turn_end .cost";
const ON_REPLY = ".block.assistant .actions.shown .cost";
const STEP_DISCLOSURE = ".steps > .disclosure";
const ON_STEPS = `${STEP_DISCLOSURE} .cost-split p:first-child`;

function openSteps({ target }: Shown) {
  target.querySelector<HTMLButtonElement>(`${STEP_DISCLOSURE} button`)!.click();
}

/** The labels of `note`'s buttons, less its cost's. */
const buttons = (note: Element) =>
  [...note.querySelectorAll("button:not(.cost)")].map(words);

/** Checks that `note` has its words, as no error, and `labels`' buttons. */
function isNote(note: Element, labels: string[]) {
  expect(words(note.querySelector(".stopped"))).toBe(NOTE);
  expect(note.querySelector(".callout")).toBeNull();
  expect(buttons(note)).toEqual(labels);
}

/** Whether `after` comes after `before` on the page. */
const follows = (before: Element | undefined, after: Element | undefined) =>
  !!before &&
  !!after &&
  !!(before.compareDocumentPosition(after) & Node.DOCUMENT_POSITION_FOLLOWING);

/** The kind of each item of the list, in order, none of which is empty. */
function kinds({ all }: Shown) {
  const items = all("li[data-index]");
  for (const item of items) {
    expect(item.children.length).toBe(1);
    expect(words(item)).not.toBe("");
    // A screen reader hears of these items and no more.
    expect(item.getAttribute("aria-setsize")).toBe(`${items.length}`);
  }
  return items.map(({ children: [{ classList }] }) =>
    classList[0] === "block" ? classList[1] : classList[0],
  );
}

/**
 * Checks that the chat's last note has Continue, two clicks on which go on
 * from it once, in its chat, with no message of the user's: the reply that
 * comes follows the note, which stays with no button, and shows its cost
 * beside the cut turn's, which `cost` selects and which shows all along.
 */
async function goesOn(shown: Shown, cost: string) {
  const { views, chat, all, notes, noBubble } = shown;
  const count = notes().length;
  const note = () => notes()[count - 1];
  await until(() => isNote(note(), ["Continue"]));
  await until(() => expect(words(all(cost)[0])).toMatch(COST));
  const figure = words(all(cost)[0]);
  const opened = kinds(shown);
  // What shows in its place from here on, for however short a time, and
  // whether the page ever says that a message is being sent.
  const figures = new Set([figure]);
  let sending = false;
  const watch = new MutationObserver(() => {
    figures.add(words(all(cost)[0]));
    sending ||= !!words(shown.target)?.includes("Sending");
  });
  watch.observe(shown.target, {
    attributes: true,
    characterData: true,
    childList: true,
    subtree: true,
  });

  const items = () => views.blocks.items;
  const marked = () =>
    items().filter(
      ({ content }) =>
        (content.kind === "pending_send" || content.kind === "user") &&
        content.continues,
    );
  const before = marked().length;
  // Two clicks in one tick, as a double click can land before the list
  // redraws.
  const chats = views.chats.length;
  const button = note().querySelector<HTMLElement>("button:not(.cost)")!;
  button.click();
  button.click();
  await until(() => expect(marked().length).toBe(before + 1));
  noBubble();

  const last = () => items().at(-1)?.content;
  await until(() =>
    expect(last()).toMatchObject({ kind: "assistant", streaming: false }),
  );
  await until(() => expect(views.chat?.run).toBe("idle"));
  expect(marked().length).toBe(before + 1);
  expect(views.blocks.chat).toBe(chat);
  expect(views.chats.length).toBe(chats);

  await until(() => {
    expect(notes().length).toBe(count);
    isNote(note(), []);
    const reply = all(".block.assistant").at(-1);
    expect(follows(note(), reply)).toBe(true);
    expect(words(reply?.querySelector(".actions.shown .cost"))).toMatch(COST);
    expect(words(all(cost)[0])).toBe(figure);
    // The continuation's thought and reply alone are new.
    expect(kinds(shown)).toEqual([...opened, "reasoning", "assistant"]);
  });
  watch.disconnect();
  expect([...figures]).toEqual([figure]);
  expect(sending).toBe(false);
  noBubble();
}

describe("a turn cut off at the model's limit, on the fake", () => {
  it("has its note and cost under a thought alone, and offers no retry", {
    timeout: 60_000,
  }, async () => {
    const shown = await start("cut_thinking", "Launch plan page");
    const { target, all, notes } = shown;
    expect(all(".block.assistant")).toEqual([]);
    expect(follows(all(".block.reasoning")[0], notes()[0])).toBe(true);
    expect(words(target)).not.toContain("Try again");
    expect(words(target)).not.toContain("No answer came back.");
    await goesOn(shown, WITH_NOTE);
  });

  it("has its note under the part of a reply that came, with its cost", {
    timeout: 60_000,
  }, async () => {
    const shown = await start("cut_answer", "Launch plan summary");
    const { all, notes } = shown;
    expect(follows(all(".block.assistant")[0], notes()[0])).toBe(true);
    await goesOn(shown, ON_REPLY);
    expect(all(WITH_NOTE)).toEqual([]);
  });

  it("has its note under its steps and reveals their cost", {
    timeout: 60_000,
  }, async () => {
    const shown = await start("cut_after_calls", "Launch notes");
    const { all, notes } = shown;
    const steps = all(STEP_DISCLOSURE)[0];
    expect(words(steps)).toMatch(/^1 step\b/);
    expect(all(".block.tool_call")).toEqual([]);
    expect(follows(steps, notes()[0])).toBe(true);
    expect(all(ON_STEPS)).toEqual([]);
    openSteps(shown);
    await goesOn(shown, ON_STEPS);
    expect(all(WITH_NOTE)).toEqual([]);
  });
});

describe("a chat that went on from a cut turn, on the fake", () => {
  it.each([
    [
      "continued_thinking",
      "Launch plan page",
      ["user", "reasoning", "turn_end", "reasoning", "assistant"],
      WITH_NOTE,
    ],
    [
      "continued_answer",
      "Launch plan summary",
      ["user", "reasoning", "assistant", "turn_end", "reasoning", "assistant"],
      ON_REPLY,
    ],
    [
      "continued_after_calls",
      "Launch notes",
      ["user", "steps", "turn_end", "reasoning", "assistant"],
      ON_STEPS,
    ],
  ] as const)(
    "shows %s as one reply, with both costs",
    {
      timeout: 60_000,
    },
    async (scenario, title, order, cost) => {
      const shown = await start(scenario, title);
      const { all, notes, noBubble } = shown;
      if (cost === ON_STEPS) openSteps(shown);
      await until(() => {
        expect(kinds(shown)).toEqual(order);
        isNote(notes()[0], []);
        expect(words(all(cost)[0])).toMatch(COST);
        const reply = all(".block.assistant").at(-1);
        expect(words(reply?.querySelector(".actions.shown .cost"))).toMatch(
          COST,
        );
      });
      noBubble();
    },
  );

  it("has a note for each cut, and goes on from the last", {
    timeout: 60_000,
  }, async () => {
    const shown = await start("continued_cut_again", "Launch plan summary");
    const { all, notes, noBubble } = shown;
    await until(() => {
      expect(kinds(shown)).toEqual([
        "user",
        "reasoning",
        "assistant",
        "turn_end",
        "reasoning",
        "assistant",
        "turn_end",
      ]);
      isNote(notes()[0], []);
      isNote(notes()[1], ["Continue"]);
      expect(all(ON_REPLY).length).toBe(2);
    });
    noBubble();
    await goesOn(shown, ON_REPLY);
    isNote(notes()[0], []);
    expect(all(ON_REPLY).length).toBe(3);
  });
});
