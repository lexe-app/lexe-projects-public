// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  Block,
  BlockContent,
  PreviewView,
} from "../../wasm/lexe_bot_wasm.js";
import { announceChanges, live } from "../lib/announce.svelte";
import { render } from "../test/mount.svelte";
import { PATHS } from "../ui/icons";
import Approval from "./Approval.svelte";

type Asks = Extract<BlockContent, { kind: "approval" }>;

const SVG = "http://www.w3.org/2000/svg";
const WHY =
  "This computer runs commands outside a sandbox, so the agent asks first.";
const ASKED = { kind: "asked", signed: false } as const;
const FROM = "Fri, Dec 18, 2026, 3:00 – 3:30 PM";
const TO = "Mon, Dec 21, 2026, 3:00 – 3:30 PM";
const NOTE =
  "Emails the 3 guests: amy@example.com, bo@example.com, dee@example.com";
/** What a move of an event will do, as its tool says, laid out. */
const PREVIEW: PreviewView = {
  subject: "other",
  name: "“Project sync”",
  detail: "Fri, Dec 18, 2026, 3:00 PM",
  rows: [
    { kind: "field", label: "Time", from: FROM, to: TO },
    { kind: "field", label: "Invites", from: null, to: "dee@example.com" },
    { kind: "text", text: "Changes how the event repeats" },
  ],
  notes: [
    {
      text: NOTE,
      list: {
        lead: "Emails the 3 guests:",
        items: ["amy@example.com", "bo@example.com", "dee@example.com"],
      },
    },
  ],
};

/**
 * A `shell` call's approval, in `state`, saying `why` it asks, and what the
 * call will do as `preview` lays it out.
 */
const approval = (
  state: Asks["state"],
  why: string | null = WHY,
  preview: PreviewView | null = null,
): Asks => ({
  kind: "approval",
  call: "c1",
  name: "shell",
  title: { action: "Running", detail: "ls" },
  input: JSON.stringify({ command: "ls" }),
  preview,
  calls_connector: false,
  shows_input: false,
  state,
  why,
  always: false,
  always_asks: false,
});

/**
 * Call `call` of HEY's tool, in `state`, as the core titles it, offering
 * Always allow if `always`.
 */
const connectorCall = (
  call: string,
  state: Asks["state"],
  always: boolean,
): Asks => ({
  ...approval(state, null, {
    subject: "other",
    name: "HEY",
    detail: "Create a to-do",
    rows: [{ kind: "text", text: "title: Milk" }],
    notes: [],
  }),
  call,
  name: "call_connector_tool",
  title: { action: "HEY · Create a to-do", detail: null },
  input: JSON.stringify({
    connector: "HEY",
    tool: "create_todo",
    arguments: { title: "Milk" },
  }),
  calls_connector: true,
  shows_input: true,
  always,
});

afterEach(() => vi.useRealTimers());

describe("an approval's card", () => {
  it("says why it asks under its question, until it is answered", () => {
    const { target, text, set } = render(Approval, {
      chat: "c",
      content: approval(ASKED),
    });
    expect(text()).toBe(`Allow: Running ls ${WHY} $ ls Deny Allow`);
    const label = target.querySelector("section")?.getAttribute("aria-label");
    expect(label).toBe("Approval: Running ls");

    set({ content: approval({ kind: "answered", allow: true, by: null }) });
    expect(text()).toBe("Allowed: Running ls");
  });

  it("says no more where the mode or the tool has it ask", () => {
    const { text } = render(Approval, {
      chat: "c",
      content: approval(ASKED, null),
    });
    expect(text()).toBe("Allow: Running ls $ ls Deny Allow");
  });

  it("may allow a connector's tool always, while it asks", () => {
    const always = (state: Asks["state"]) => ({
      ...approval(state, null),
      always: true,
    });
    const { text, set } = render(Approval, {
      chat: "c",
      content: always(ASKED),
    });
    expect(text()).toBe("Allow: Running ls $ ls Deny Always allow Allow");

    set({ content: always({ kind: "answering", allow: true }) });
    expect(text()).toBe("Allow: Running ls $ ls Allowing…");
  });

  it("marks Deny and Allow with a symbol, which isn't read out", () => {
    const { control } = render(Approval, {
      chat: "c",
      content: { ...approval(ASKED, null), always: true },
    });
    const symbols = { Deny: PATHS.x, Allow: PATHS.check };
    for (const [name, path] of Object.entries(symbols)) {
      const symbol = control(name).querySelector("svg");
      expect(symbol?.getAttribute("aria-hidden")).toBe("true");
      const drawn = document.createElementNS(SVG, "svg");
      drawn.innerHTML = path;
      const shapes = [...(symbol?.children ?? [])].map((e) => e.outerHTML);
      expect(shapes).toEqual([...drawn.children].map((e) => e.outerHTML));
    }
    expect(control("Always allow").querySelector("svg")).toBeNull();
  });

  it("allows a tool that asks every time, or may, only once", () => {
    // As the core reads a bound call whose home says nothing of the tool.
    const { text } = render(Approval, {
      chat: "c",
      content: { ...approval(ASKED, null), always: false, always_asks: true },
    });
    expect(text()).toBe("Allow: Running ls $ ls Deny Allow");
  });

  it("says what the call will do, laid out, until it is answered", () => {
    for (const state of [ASKED, { kind: "answering", allow: true } as const]) {
      const { lines, text, set } = render(Approval, {
        chat: "c",
        content: approval(state, WHY, PREVIEW),
      });
      // Under the question and why, above the input: what it acts on, a
      // row for each thing it does, a change read out from and to, and the
      // note last.
      expect(lines().slice(0, 7)).toEqual([
        WHY,
        "“Project sync”",
        "Fri, Dec 18, 2026, 3:00 PM",
        `Time: from ${FROM} to ${TO}`,
        "Invites: dee@example.com",
        "Changes how the event repeats",
        NOTE,
      ]);
      const shown = text();
      expect(shown.indexOf(NOTE)).toBeLessThan(shown.indexOf("$ ls"));

      const answered = { kind: "answered", allow: true, by: null } as const;
      set({ content: approval(answered, WHY, PREVIEW) });
      expect(text()).toBe("Allowed: Running ls");
    }
  });

  it("shows a change's sides apart, with an arrow and no words", () => {
    const { target } = render(Approval, {
      chat: "c",
      content: approval(ASKED, null, PREVIEW),
    });
    const [change, invites] = target.querySelectorAll(".entry");
    const visible = (e: Element) => {
      const shown = e.cloneNode(true) as Element;
      for (const hidden of shown.querySelectorAll(".sr-only")) hidden.remove();
      return shown.textContent?.replace(/\s+/g, " ").trim();
    };
    expect(visible(change)).toBe(`Time ${FROM} ${TO}`);
    expect(change.querySelector(".from")?.textContent).toContain(FROM);
    const arrow = change.querySelector(".to svg");
    expect(arrow?.getAttribute("aria-hidden")).toBe("true");
    expect(visible(invites)).toBe("Invites dee@example.com");
    expect(invites.querySelector(".from, svg")).toBe(null);
  });

  it("shows each note apart, after the rows, with an icon", () => {
    const { target } = render(Approval, {
      chat: "c",
      content: approval(ASKED, null, PREVIEW),
    });
    const notice = target.querySelector(".notice");
    expect(notice?.textContent?.trim()).toBe(NOTE);
    expect(notice?.getAttribute("role")).toBe("note");
    expect(notice?.querySelector("svg")).not.toBe(null);
    expect(notice?.previousElementSibling?.className).toContain("rows");
  });

  it("leaves out its call's detail while a preview says more", () => {
    const { target, set } = render(Approval, {
      chat: "c",
      content: approval(ASKED, null, PREVIEW),
    });
    const question = () => target.querySelector("h3")?.textContent?.trim();
    expect(question()).toBe("Allow: Running");

    const answered = { kind: "answered", allow: true, by: null } as const;
    set({ content: approval(answered, null, PREVIEW) });
    expect(question()?.replace(/\s+/g, " ")).toBe("Allowed: Running ls");
  });

  /** The approval of a call that `preview` lays out, of an event. */
  const ofEvent = (preview: Partial<PreviewView>): Asks => ({
    ...approval(ASKED, null, { ...PREVIEW, ...preview }),
    title: { action: "Changing an event", detail: null },
  });

  it("shows a changed event, then its changes in a card of their own", () => {
    const { target, lines } = render(Approval, {
      chat: "c",
      content: ofEvent({ subject: "changed_event" }),
    });
    expect(lines()).toEqual([
      "“Project sync”",
      "Fri, Dec 18, 2026, 3:00 PM",
      "Changes",
      `Time: from ${FROM} to ${TO}`,
      "Invites: dee@example.com",
      "Changes how the event repeats",
      NOTE,
    ]);
    const [entry, changes, ...more] = target.querySelectorAll(".card");
    expect(more).toEqual([]);
    expect(entry.textContent).toContain("“Project sync”");
    expect(entry.querySelector(".rows")).toBe(null);
    expect(changes.querySelectorAll(".entry, .text").length).toBe(3);
  });

  it("shows a deleted event, then what else it does, without a label", () => {
    const text = "Deletes every occurrence";
    const { target, lines, set } = render(Approval, {
      chat: "c",
      content: ofEvent({
        subject: "deleted_event",
        rows: [{ kind: "text", text }],
        notes: [],
      }),
    });
    const event = ["“Project sync”", "Fri, Dec 18, 2026, 3:00 PM"];
    expect(lines()).toEqual([...event, text]);
    expect(target.querySelectorAll(".card").length).toBe(2);

    // No second card where there is nothing more to say.
    set({
      content: ofEvent({ subject: "deleted_event", rows: [], notes: [] }),
    });
    expect(lines()).toEqual(event);
    expect(target.querySelectorAll(".card").length).toBe(1);
  });

  it("shows an added event with its rows in its own card", () => {
    const place = "Harbor Room, 4th floor";
    const { target, lines } = render(Approval, {
      chat: "c",
      content: ofEvent({
        subject: "added_event",
        rows: [{ kind: "field", label: "Place", from: null, to: place }],
      }),
    });
    expect(lines()).toEqual([
      "“Project sync”",
      "Fri, Dec 18, 2026, 3:00 PM",
      `Place: ${place}`,
      NOTE,
    ]);
    const [entry, ...more] = target.querySelectorAll(".card");
    expect(more).toEqual([]);
    expect(entry.textContent).toContain(place);
  });

  it("keeps an event's input under Details, closed at first", () => {
    const { target, click, set } = render(Approval, {
      chat: "c",
      content: ofEvent({ subject: "changed_event" }),
    });
    const input = () => target.querySelector(".input");
    expect(input()).toBe(null);
    click("Details");
    expect(input()).not.toBe(null);

    // An older home says nothing of the call, whose input then shows.
    set({ content: { ...approval(ASKED, null), name: "update_event" } });
    expect(target.querySelector(".card, [aria-expanded]")).toBe(null);
    expect(input()).not.toBe(null);
  });

  it("shows an older home's sentences, its first line strong", () => {
    const moved = {
      subject: "other" as const,
      name: "“cool event with cool people”, Fri, Dec 18, 2026, 12:30 PM",
      detail: null,
      rows: [
        { kind: "text", text: "Moves the event to Fri, Dec 18, 2026" } as const,
        { kind: "text", text: "Emails the guest, bo@example.com" } as const,
      ],
      notes: [],
    };
    const { target, lines } = render(Approval, {
      chat: "c",
      content: approval(ASKED, WHY, moved),
    });
    expect(lines()).toEqual([
      WHY,
      moved.name,
      "Moves the event to Fri, Dec 18, 2026",
      "Emails the guest, bo@example.com",
    ]);
    expect(target.querySelector(".name")?.textContent).toBe(moved.name);
    expect(target.querySelector(".entry, .arrow, .notice")).toBe(null);
  });

  it("shows a name alone, where its tool says no more", () => {
    const named = {
      subject: "other" as const,
      name: "Deletes it",
      detail: null,
      rows: [],
      notes: [],
    };
    const { target, lines } = render(Approval, {
      chat: "c",
      content: approval(ASKED, WHY, named),
    });
    expect(lines()).toEqual([WHY, "Deletes it"]);
    expect(target.querySelector(".rows, .notice")).toBe(null);
  });

  it("adds nothing where the tool says nothing more", () => {
    const { target, text } = render(Approval, {
      chat: "c",
      content: approval(ASKED),
    });
    expect(text()).toBe(`Allow: Running ls ${WHY} $ ls Deny Allow`);
    const parts = [...(target.querySelector("section")?.children ?? [])];
    const tags = parts.map((part) => part.tagName);
    expect(tags).toEqual(["HEADER", "P", "DIV", "DIV"]);
  });

  it("names a connector and its tool, with the input under Details", () => {
    const { target, text, control, click, set } = render(Approval, {
      chat: "c",
      content: connectorCall("c2", ASKED, true),
    });
    const input = () => target.querySelector(".input");
    expect(text()).toBe(
      "Allow: HEY · Create a to-do title: Milk Details Deny Always allow Allow",
    );
    expect(control("Details").getAttribute("aria-expanded")).toBe("false");
    expect(input()).toBe(null);

    // It stays closed as the user answers, and opens when asked.
    set({
      content: connectorCall("c2", { kind: "answering", allow: true }, false),
    });
    expect(input()).toBe(null);
    click("Details");
    expect(input()).not.toBe(null);
  });

  it("shows a connector's input at first without Always allow", () => {
    const { target, control, lines } = render(Approval, {
      chat: "c",
      content: connectorCall("c3", ASKED, false),
    });
    expect(control("Details").getAttribute("aria-expanded")).toBe("true");
    expect(target.querySelector(".input")).not.toBe(null);
    expect(lines()[0]).toBe("title: Milk");
    expect(target.querySelector(".summary")).toBe(null);
  });

  it("shows a connector's input at first where its lines show part", () => {
    const { target, control, text } = render(Approval, {
      chat: "c",
      content: { ...connectorCall("c4", ASKED, true), shows_input: false },
    });
    expect(control("Details").getAttribute("aria-expanded")).toBe("true");
    expect(target.querySelector(".input")).not.toBe(null);
    expect(text()).toContain("Deny Always allow Allow");
  });

  it("shows each line as the text it is", () => {
    const said = ["<b>Sync</b> &amp;", "[Sync](https://evil.example) *now*"];
    const preview = {
      subject: "other" as const,
      name: said[0],
      detail: null,
      rows: [{ kind: "text", text: said[1] } as const],
      notes: [],
    };
    const { target, lines } = render(Approval, {
      chat: "c",
      content: approval(ASKED, null, preview),
    });
    expect(lines()).toEqual(said);
    expect(target.querySelector("b, a, em")).toBe(null);
  });

  it("shows a list of texts one to a line", () => {
    const input = { to: ["ada@example.com"], attachments: ["a.pdf", "b.csv"] };
    const content = {
      ...approval(ASKED, null),
      name: "send_mail",
      input: JSON.stringify(input),
    };
    const { target } = render(Approval, { chat: "c", content });
    const shown = [...target.querySelectorAll("dd")].map(
      (dd) => dd.textContent,
    );
    expect(shown).toEqual(["ada@example.com", "a.pdf\nb.csv"]);
  });

  it("is read out with why", () => {
    vi.useFakeTimers();
    const said = (why: string | null, always = false) => {
      const shown: Block = { key: "a", at: null, content: approval(ASKED) };
      const content = { ...approval(ASKED, why), always };
      const block = { ...shown, key: "b", content };
      const before = { chat: "c", items: [shown] };
      announceChanges(before, {
        kind: "blocks",
        chat: "c",
        keys: null,
        blocks: [block],
      });
      vi.runAllTimers();
      return live.message;
    };
    expect(said(WHY)).toBe(
      `The agent asks first: Running ls. ${WHY} Choose Allow or Deny.`,
    );
    expect(said(null)).toBe(
      "The agent asks first: Running ls. Choose Allow or Deny.",
    );
    expect(said(null, true)).toBe(
      "The agent asks first: Running ls. Choose Allow, Always allow or Deny.",
    );
  });
});
