// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CountryView, Intent } from "../../wasm/lexe_bot_wasm.js";
import { LOCAL_TZ } from "../lib/format";
import { startApp, until } from "../test/app";
import { BOX, fillBox } from "../test/box";
import { sizeMessageList } from "../test/list";
import { city } from "./about";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
// `makeClient` binds the core's time zones, so bind them here, the
// countries once the fake has loaded the module.
vi.mock("../lib/client", async (actual) => {
  const wasm = await import("../../wasm/lexe_bot_wasm.js");
  let countries: CountryView[] | undefined;
  return {
    ...(await actual<object>()),
    makeClient,
    get countries() {
      countries ??= wasm.countries();
      return countries;
    },
    zoneView: wasm.zoneView,
  };
});

sizeMessageList();

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

afterEach(() => vi.restoreAllMocks());

/**
 * The app on the fake, signed in, at `path`, once the account's settings
 * have come: About you's card and its controls, and the intents sent
 * since.
 */
const NAME = "/settings?detail=name";
const ZONE = "/settings?detail=time_zone";

async function start(path = NAME) {
  const app = await startApp("signed_in", path);
  const { views, target, flushSync } = app;
  await until(() => expect(views.settings).not.toBeNull());
  flushSync();

  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  const intents = vi.spyOn(Client.prototype, "dispatch");
  const sent = () =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === "set_about");
  const about = () => views.settings!.about;
  const section = () => target.querySelector<HTMLElement>(".detail .card");
  const field = () => section()!.querySelector<HTMLInputElement>("input")!;
  const type = (name: string) => {
    field().value = name;
    field().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const leave = () => {
    field().dispatchEvent(new FocusEvent("blur"));
    flushSync();
  };
  const radio = (label: string) =>
    [...section()!.querySelectorAll("label.option")]
      .find((l) => words(l)?.startsWith(label))!
      .querySelector("input")!;
  /** The button that the label `label` of the time zone's box names. */
  const box = (label: string) => {
    const found = [
      ...section()!.querySelectorAll<HTMLLabelElement>(".zone label"),
    ].find((l) => words(l) === label)!;
    return section()!.querySelector<HTMLElement>(`[id="${found.htmlFor}"]`)!;
  };
  /** The time zone's boxes, by their labels, and what each shows. */
  const boxes = () =>
    [...section()!.querySelectorAll(".zone label")].map((label) => [
      words(label),
      words(box(words(label)!)),
    ]);
  const rows = () => [
    ...section()!.querySelectorAll<HTMLElement>("[role=menuitemradio]"),
  ];
  /** Opens the box `label` names, or closes it. */
  const press = (label: string) => {
    box(label).click();
    flushSync();
  };
  /** What the box `label` names offers: its first rows, and the one checked. */
  const offers = (label: string, first: number) => {
    press(label);
    const names = rows().slice(0, first).map(words);
    const checked = rows()
      .filter((row) => row.getAttribute("aria-checked") === "true")
      .map(words);
    const groups = [...section()!.querySelectorAll("[role=menu] legend")];
    press(label);
    return { names, checked, groups: groups.map(words) };
  };
  /** Picks `option`, by its words, in the box `label` names. */
  const pick = (label: string, option: string) => {
    press(label);
    rows()
      .find((row) => words(row) === option)!
      .click();
    flushSync();
  };
  const lines = () => [...section()!.querySelectorAll("p")].map(words);
  return {
    ...app,
    navigate: (await import("../lib/router.svelte")).navigate,
    sent,
    about,
    section,
    field,
    type,
    leave,
    radio,
    boxes,
    offers,
    pick,
    lines,
  };
}

/** The line under the time zone's boxes, of the zone `name`. */
const clock = (name: string) =>
  new RegExp(`^It's [A-Z][a-z]+day, \\d+:\\d\\d\\s[AP]M in ${name}\\.$`);

describe("About you, in Settings on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("starts with neither set", { timeout: 30_000 }, async () => {
    const { target, field, radio, boxes, lines, navigate, flushSync } =
      await start();
    expect(words(target.querySelector("h1"))).toBe("Name");
    expect(lines()).toEqual([
      "Your agent uses this name and time zone in every chat. You can also " +
        "tell your agent to change the name or time zone.",
    ]);
    expect(field().value).toBe("");
    expect(field().placeholder).toBe("What should your agent call you?");
    navigate(ZONE);
    flushSync();
    expect(words(radio("Same").closest("label"))).toBe(
      `Same as my device (${city(LOCAL_TZ)} now)`,
    );
    expect(radio("Same").checked).toBe(true);
    expect(boxes()).toEqual([]);
  });

  it("saves the name on leaving the field or Enter, on one line", {
    timeout: 30_000,
  }, async () => {
    const { sent, about, field, type, leave, lines } = await start();

    type("  Robert \t Lee ");
    expect(sent()).toEqual([]);
    leave();
    expect(sent()).toEqual([
      { kind: "set_about", field: { kind: "name", name: "Robert Lee" } },
    ]);
    await until(() => expect(about().name).toBe("Robert Lee"));
    await until(() => expect(lines()).toContain("Name saved"));
    expect(field().value).toBe("Robert Lee");
    expect(about().name_changed?.by).toBe("user");

    // Leaving again saves nothing; typing hides what was saved.
    leave();
    expect(sent()).toHaveLength(1);
    type("Rob");
    expect(lines()).not.toContain("Name saved");
    field().dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await until(() => expect(about().name).toBe("Rob"));
    expect(sent()).toHaveLength(2);

    // An empty field clears it.
    type("");
    leave();
    await until(() => expect(about().name).toBeNull());
    expect(field().value).toBe("");
  });

  it("counts from 80% on, and won't save past the limit", {
    timeout: 30_000,
  }, async () => {
    const { sent, section, field, type, leave } = await start();
    const count = () => words(section()!.querySelector(".count"));

    type("a".repeat(47));
    expect(count()).toBeUndefined();
    type("a".repeat(48));
    expect(count()).toBe("48 of 60");
    const long = "a".repeat(61);
    type(long);
    expect(count()).toBe("61 of 60, 1 over");
    expect(field().getAttribute("aria-invalid")).toBe("true");
    leave();
    expect(sent()).toEqual([]);
    // What the user typed stays whole.
    expect(field().value).toBe(long);
  });

  it("saves the device's zone, then a country of one zone at once", {
    timeout: 30_000,
  }, async () => {
    const { flushSync, sent, about, radio, boxes, pick, lines } =
      await start(ZONE);

    radio("A time zone I choose").click();
    flushSync();
    expect(sent().at(-1)).toEqual({
      kind: "set_about",
      field: { kind: "tz", tz: LOCAL_TZ },
    });
    await until(() => expect(about().tz).toBe(LOCAL_TZ));
    await until(() => {
      flushSync();
      expect(lines()).toContain("Time zone saved");
    });

    pick("Country", "Germany");
    expect(sent().at(-1)).toEqual({
      kind: "set_about",
      field: { kind: "tz", tz: "Europe/Berlin" },
    });
    await until(() => expect(about().tz).toBe("Europe/Berlin"));
    await until(() => {
      flushSync();
      expect(boxes()).toEqual([["Country", "Germany"]]);
    });
    expect(lines()).toContainEqual(
      expect.stringMatching(clock("Central European Time")),
    );
    expect(lines()).toContain("Time zone saved");

    radio("Same").click();
    flushSync();
    await until(() => expect(about().tz).toBeNull());
    await until(() => {
      flushSync();
      expect(boxes()).toEqual([]);
    });
    expect(radio("Same").checked).toBe(true);
  });

  it("saves nothing for a country of several zones until a place is " +
    "picked, which stays shown", { timeout: 30_000 }, async () => {
    const { dispatch, flushSync, sent, about, boxes, offers, pick, lines } =
      await start(ZONE);
    dispatch({ kind: "set_about", field: { kind: "tz", tz: "Asia/Tokyo" } });
    await until(() => {
      flushSync();
      expect(boxes()).toEqual([["Country", "Japan"]]);
    });

    pick("Country", "United States");
    expect(sent()).toHaveLength(1);
    expect(boxes()).toEqual([
      ["Country", "United States"],
      ["State or time zone", "Choose one"],
    ]);
    expect(offers("State or time zone", 1)).toEqual({
      names: ["Eastern Time"],
      checked: [],
      groups: ["By time zone", "By state"],
    });
    // Picking the country shown again changes nothing.
    pick("Country", "United States");
    expect(sent()).toHaveLength(1);
    expect(lines()).not.toContainEqual(expect.stringMatching(/^It's /));
    expect(lines()).not.toContain("Time zone saved");

    // Texas, though its zone alone tells only Central Time.
    pick("State or time zone", "Texas");
    expect(sent().at(-1)).toEqual({
      kind: "set_about",
      field: { kind: "tz", tz: "America/Chicago" },
    });
    await until(() => expect(about().tz).toBe("America/Chicago"));
    await until(() => {
      flushSync();
      expect(lines()).toContain("Time zone saved");
    });
    expect(boxes()).toEqual([
      ["Country", "United States"],
      ["State or time zone", "Texas"],
    ]);
    expect(lines()).toContainEqual(
      expect.stringMatching(clock("Central Time")),
    );
    pick("Country", "United States");
    expect(boxes()[1]).toEqual(["State or time zone", "Texas"]);

    // A country whose second list has no groups.
    pick("Country", "Canada");
    expect(offers("Province or territory", 0).groups).toEqual([]);
    pick("Province or territory", "Ontario");
    await until(() => expect(about().tz).toBe("America/Toronto"));
    expect(sent()).toHaveLength(3);
  });

  it("shows a saved zone's country and place when the page opens again", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, flushSync, about, boxes, offers, pick, lines } =
      await start(ZONE);
    dispatch({ kind: "set_about", field: { kind: "tz", tz: "Asia/Tokyo" } });
    await until(() => {
      flushSync();
      expect(boxes()).toEqual([["Country", "Japan"]]);
    });
    pick("Country", "Canada");
    pick("Province or territory", "Ontario");
    await until(() => expect(about().tz).toBe("America/Toronto"));

    const go = (path: string) => {
      history.pushState(null, "", path);
      dispatchEvent(new PopStateEvent("popstate"));
      flushSync();
    };
    go("/");
    go(ZONE);
    // Of Ontario's zone, which Canada's list doesn't name.
    await until(() => {
      flushSync();
      expect(boxes()).toEqual([
        ["Country", "Canada"],
        ["Province or territory", "Eastern Time"],
      ]);
    });
    // It is offered as it shows, above the ones that the list names.
    expect(offers("Province or territory", 2)).toEqual({
      names: ["Eastern Time", "Alberta"],
      checked: ["Eastern Time"],
      groups: [],
    });
    expect(lines()).toContainEqual(
      expect.stringMatching(clock("Eastern Time")),
    );
  });

  it("shows a zone of no country as it is", { timeout: 30_000 }, async () => {
    const { dispatch, flushSync, about, boxes, offers, lines } =
      await start(ZONE);
    dispatch({ kind: "set_about", field: { kind: "tz", tz: "UTC" } });
    await until(() => expect(about().tz).toBe("UTC"));
    await until(() => {
      flushSync();
      expect(boxes()).toEqual([["Country", "UTC"]]);
    });
    expect(offers("Country", 2)).toEqual({
      names: ["UTC", "Afghanistan"],
      checked: ["UTC"],
      groups: [],
    });
    expect(lines()).toContainEqual(expect.stringMatching(clock("UTC")));

    // One the browser doesn't know, without its clock.
    dispatch({ kind: "set_about", field: { kind: "tz", tz: "Mars/Base" } });
    await until(() => expect(about().tz).toBe("Mars/Base"));
    await until(() => {
      flushSync();
      expect(boxes()).toEqual([["Country", "Mars/Base"]]);
    });
    expect(lines()).not.toContainEqual(expect.stringMatching(/^It's /));
  });

  it("keeps the user's edit as the agent changes the name", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, flushSync, about, field, type, leave, lines } =
      await start();
    type("Nicky");

    // The fake's agent takes "call me" to set the name.
    dispatch({
      kind: "send",
      chat: null,
      text: "Call me Robert",
      model: null,
    });
    await until(() => expect(about().name).toBe("Robert"));
    await until(() => {
      flushSync();
      expect(lines().at(-1)).toMatch(
        /^Your agent changed the name today at .*[AP]M\.$/,
      );
    });
    expect(field().value).toBe("Nicky");

    // Saved, the user's name wins.
    leave();
    await until(() => expect(about().name).toBe("Nicky"));
    await until(() => {
      flushSync();
      expect(lines().at(-1)).toBe("Name saved");
    });
  });

  it("is linked from the agent's call in a chat", {
    timeout: 30_000,
  }, async () => {
    const { target, shows, flushSync, about } = await start("/");
    const box = target.querySelector<HTMLElement>(BOX)!;
    fillBox(box, "Call me Robert, time zone Asia/Tokyo");
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await shows("Changed your details");
    expect(about()).toMatchObject({ name: "Robert", tz: "Asia/Tokyo" });

    const link = [...target.querySelectorAll("a")].find(
      (a) => words(a) === "About you",
    )!;
    link.click();
    await until(() => {
      flushSync();
      expect(location.pathname + location.search).toBe(NAME);
      expect(document.activeElement?.id).toBe("about-title");
    });
    const section = target.querySelector(".detail .card")!;
    expect(section.querySelector("input")!.value).toBe("Robert");
  });
});
