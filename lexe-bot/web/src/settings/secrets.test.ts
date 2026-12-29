// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  HomeState,
  HomeView,
  Intent,
  SecretChangeView,
  SecretFieldView,
  SecretUseView,
  SecretView,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import HomeSecrets from "./HomeSecrets.svelte";
import { deleteDialog, fieldError, savingWait, usesLine } from "./secrets";

const sent = vi.hoisted(() => [] as Intent[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: Intent) => sent.push(intent),
  views: { credits: null },
}));
afterEach(() => {
  sent.length = 0;
});

const home = (state: HomeState) => ({ name: "Cloud", state }) as HomeView;

describe("a secret's line", () => {
  it("names each use, with the sites a request may reach", () => {
    const line = (uses: SecretUseView[], sites: string[]) =>
      usesLine({ name: "key", uses, sites });
    expect(line(["request"], ["api.a.com"])).toBe("In requests to api.a.com");
    expect(line(["request", "program"], ["a.com", "b.com", "c.com"])).toBe(
      "In requests to a.com, b.com and c.com and programs on the computer",
    );
    expect(line(["program", "unknown"], [])).toBe(
      "In programs on the computer",
    );
    expect(line(["unknown"], [])).toBe("In a use this version doesn't know");
  });
});

describe("a change's refusal", () => {
  const failed = (field: "name" | null, deleting = false) =>
    ({
      name: "key",
      deleting,
      state: { kind: "failed", field, why: "Not so" },
    }) as SecretChangeView;

  it("shows by its field alone", () => {
    expect(fieldError(failed("name"), "name")).toBe("Not so");
    expect(fieldError(failed("name"), "value")).toBeNull();
    expect(fieldError(failed(null), null)).toBe("Not so");
    expect(fieldError(failed(null), "name")).toBeNull();
    const saving = { ...failed(null), state: { kind: "saving" } };
    expect(fieldError(saving as SecretChangeView, null)).toBeNull();
    expect(fieldError(null, null)).toBeNull();
  });
});

describe("a change's wait", () => {
  it("is nothing once the home is up, and else what it waits for", () => {
    expect(savingWait(home({ kind: "online" } as HomeState), null)).toBeNull();
    expect(savingWait(home({ kind: "asleep" }), null)).toBe(
      "Cloud is asleep. Cloud saves the change once it wakes.",
    );
    expect(savingWait(home({ kind: "waking" } as HomeState), null)).toBe(
      "Cloud is waking. Cloud saves the change once it's up.",
    );
    expect(savingWait(home({ kind: "connecting" }), null)).toBe(
      "Connecting to Cloud…",
    );
  });
});

describe("a delete's question", () => {
  it("names the secret and what it ends", () => {
    expect(deleteDialog(home({ kind: "asleep" }), "stripe-key")).toEqual({
      title: "Delete stripe-key?",
      body:
        "Cloud deletes the value of stripe-key, so your agent can no longer " +
        "use stripe-key. A request or a program that needs stripe-key then " +
        "fails.",
      confirmLabel: "Delete",
    });
  });
});

/** What a cloud home online keeps. */
const KEPT: SecretView[] = [
  { name: "deploy-key", uses: ["program"], sites: [] },
  {
    name: "stripe-key",
    uses: ["request", "page"],
    sites: ["api.stripe.com", "dashboard.stripe.com"],
  },
];

/**
 * A cloud home online keeping `KEPT`, which takes a change of uses if
 * `sets_uses`, and shows `change`.
 */
function cloud(
  sets_uses: boolean,
  change: SecretChangeView | null = null,
): HomeView {
  return {
    id: "cloud",
    name: "Cloud",
    kind: "cloud",
    state: { kind: "online", computer: "ready" },
    selected: false,
    disk: null,
    deletion: null,
    sandbox: null,
    update: null,
    files_gone_before: null,
    connections: [],
    connectors: [],
    connect: { can: null, flow: null, listed: null },
    new_chat: { kind: "plain", suggestions: [] },
    files: {
      folder: null,
      file: null,
      changes_files: false,
      has_trash: false,
      trash: null,
    },
    memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
    secrets: { kept: KEPT, change, sets_uses },
    level: null,
    enclave: null,
  };
}

/** stripe-key's change of uses, `state`. */
const changing = (state: SecretChangeView["state"]): SecretChangeView => ({
  name: "stripe-key",
  deleting: false,
  accepted: true,
  state,
});

/** A refusal of stripe-key's change of uses about `field`. */
const refused = (field: SecretFieldView | null, why: string) =>
  changing({ kind: "failed", field, why });

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** The block of `home`'s secrets, and its controls. */
function show(home: HomeView) {
  const page = render(HomeSecrets, { home });
  const { target } = page;
  const buttons = (within: Element) =>
    [...within.querySelectorAll("button")].map(words);
  /** Each secret's buttons, in order. */
  const rows = () => [...target.querySelectorAll("li")].map(buttons);
  const row = (name: string) =>
    [...target.querySelectorAll("li")].find(
      (li) => words(li.querySelector(".name")) === name,
    )!;
  const press = (name: string, within: Element = target) => {
    [...within.querySelectorAll("button")]
      .find((b) => words(b) === name)!
      .click();
    flushSync();
  };
  const form = () => target.querySelector("form");
  const heading = () => words(form()?.querySelector("h5"));
  /** The field labelled `label`, a checkbox by its words' start. */
  const field = (label: string): HTMLInputElement | null => {
    const found = [...target.querySelectorAll("label")].find((l) =>
      words(l)?.startsWith(label),
    );
    if (!found) return null;
    const id = found.getAttribute("for");
    return id ? target.querySelector(`#${id}`) : found.querySelector("input");
  };
  const checked = () =>
    [...target.querySelectorAll<HTMLInputElement>("[type=checkbox]")].map(
      (box) => box.checked,
    );
  const type = (label: string, text: string) => {
    const typed = field(label)!;
    typed.value = text;
    typed.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const tick = (label: string) => {
    field(label)!.click();
    flushSync();
  };
  return {
    ...page,
    rows,
    row,
    press,
    form,
    heading,
    field,
    checked,
    type,
    tick,
  };
}

describe("a secret's edit", () => {
  it("shows only on a home that takes it, before Delete", () => {
    const page = show(cloud(false));
    expect(page.rows()).toEqual([["Delete"], ["Delete"]]);
    page.set({ home: cloud(true) });
    expect(page.rows()).toEqual([
      ["Edit", "Delete"],
      ["Edit", "Delete"],
    ]);
  });

  it("opens filled in, with neither a name nor a value, and sends the uses and sites alone", () => {
    const page = show(cloud(true));
    page.press("Edit", page.row("stripe-key"));
    expect(page.heading()).toBe("Edit stripe-key");
    expect(words(page.form()?.querySelector("h5 + p"))).toBe(
      "The value stays as it is.",
    );
    expect(page.field("Name")).toBeNull();
    expect(page.field("Value")).toBeNull();
    expect(page.form()?.querySelector("input:not([type=checkbox])")).toBeNull();
    expect(page.checked()).toEqual([true, false, true]);
    const sites = page.field("Sites, one per line");
    expect(sites?.value).toBe("api.stripe.com\ndashboard.stripe.com");

    page.tick("Typed into a page");
    page.type("Sites, one per line", "api.stripe.com");
    page.press("Save");
    expect(sent).toEqual([
      {
        kind: "set_secret_uses",
        home: "cloud",
        name: "stripe-key",
        uses: ["request"],
        sites: "api.stripe.com",
      },
    ]);
  });

  it("shows a refusal on its field, and the name's over the buttons", () => {
    const page = show(cloud(true));
    page.press("Edit", page.row("stripe-key"));
    const why = "a.com:443 isn't a site's domain name";
    page.set({ home: cloud(true, refused("sites", why)) });
    const sites = page.field("Sites, one per line")!;
    expect(sites.getAttribute("aria-invalid")).toBe("true");
    const note = page.target.querySelector(`#${sites.id}-note`);
    expect(note?.className).toContain("error-text");
    expect(words(note)).toBe(why);

    const gone = "No secret is named stripe-key";
    page.set({ home: cloud(true, refused("name", gone)) });
    expect(words(page.form()?.querySelector("[role=alert]"))).toBe(gone);
  });

  it("waits while it saves, and closes once done", () => {
    const page = show(cloud(true));
    page.press("Edit", page.row("stripe-key"));
    page.press("Save");
    page.set({ home: cloud(true, changing({ kind: "saving" })) });
    const disabled = [...page.target.querySelectorAll("li button")].map(
      (button) => (button as HTMLButtonElement).disabled,
    );
    expect(disabled).toEqual([true, true, true, true]);
    const save = page.form()?.querySelector("[type=submit]");
    expect(words(save)).toBe("Saving…");

    page.set({ home: cloud(true, changing({ kind: "done" })) });
    expect(page.form()).toBeNull();
    expect(sent.at(-1)).toEqual({
      kind: "dismiss_secret_change",
      home: "cloud",
    });
  });

  it("hides Add while open, and opens in place of the form that adds one", () => {
    const page = show(cloud(true));
    const adds = () =>
      [...page.target.querySelectorAll("button")].filter(
        (button) => words(button) === "Add a secret",
      );
    page.press("Edit", page.row("stripe-key"));
    expect(adds()).toEqual([]);
    page.press("Cancel");
    expect(page.form()).toBeNull();
    expect(adds()).toHaveLength(1);

    page.press("Add a secret");
    expect(page.heading()).toBe("Add a secret");
    expect(page.field("Value")?.type).toBe("password");
    expect(page.checked()).toEqual([false, false, false]);
    expect(page.field("Sites, one per line")).toBeNull();
    expect(adds()).toEqual([]);

    page.press("Edit", page.row("deploy-key"));
    expect(page.target.querySelectorAll("form")).toHaveLength(1);
    expect(page.heading()).toBe("Edit deploy-key");
    expect(page.field("Name")).toBeNull();
    expect(page.checked()).toEqual([false, true, false]);
    expect(adds()).toEqual([]);
    expect(sent).toEqual([]);
  });
});
