// @vitest-environment happy-dom
import type { ComponentProps } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  EmailChange,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import SettingsPage from "../settings/SettingsPage.svelte";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import CodePage from "./CodePage.svelte";
import { takeCodes } from "./mailedCode";
import SignedOut from "./SignedOut.svelte";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  checkPassword: () => null,
}));

const sent: { kind: string }[] = [];
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
} as unknown as Client);

const KEY = "lexe-bot:mailed-code";
const MINUTE = 60_000;
const channels: BroadcastChannel[] = [];
const stops: (() => void)[] = [];
afterEach(() => {
  sent.length = 0;
  localStorage.clear();
  for (const channel of channels.splice(0)) channel.close();
  for (const stop of stops.splice(0)) stop();
  history.replaceState(null, "", "/");
});

/** The link's page, in another tab: what it heard, and how it posts. */
function linkPage() {
  const channel = new BroadcastChannel("lexe-bot:mailed-code");
  channels.push(channel);
  const heard: unknown[] = [];
  channel.onmessage = ({ data }) => heard.push(data);
  const post = (code: string) =>
    channel.postMessage({ kind: "code", id: "page", code });
  return { heard, post };
}

/** A tab at a code step whose code was mailed at `since`: the codes it took. */
function waitingTab(since = Date.now() - MINUTE) {
  const taken: string[] = [];
  stops.push(takeCodes(since, (code) => taken.push(code)));
  return taken;
}

/** The record, as the link's page keeps it, `ago` ms old. */
const keep = (code: string, ago = 0) =>
  localStorage.setItem(KEY, JSON.stringify({ code, at: Date.now() - ago }));

/** The page that a link to `/code#<fragment>` opens. */
function open(fragment: string) {
  history.replaceState(null, "", `/code#${fragment}`);
  return render(CodePage, {});
}

describe("the page that a code mail's link opens", () => {
  it("takes the code out of the address at once", () => {
    open("abcd-2345");
    expect(location.hash).toBe("");
    expect(location.href).toBe(`${location.origin}/code`);
  });

  for (const fragment of [
    "",
    "abcd2",
    "abcd234",
    "abcd-234",
    "abcd-2345-wxyz",
    "abcd_2345",
  ]) {
    it(`finds no code in "#${fragment}"`, () => {
      const { lines } = open(fragment);
      expect(lines()).toContain(
        "This link holds no code. Use the code in your mail.",
      );
      expect(document.querySelector("h1")?.textContent).toBe("No code here");
      expect(localStorage.getItem(KEY)).toBeNull();
    });
  }

  // Six characters, or eight with the dash put back, in lowercase.
  for (const [fragment, code] of [
    ["ABCD2345", "abcd-2345"],
    ["ABCD23", "abcd23"],
  ] as const) {
    it(`says a waiting tab took the code in "#${fragment}"`, async () => {
      const taken = waitingTab();
      const { lines } = open(fragment);
      await vi.waitFor(() =>
        expect(document.querySelector("h1")?.textContent).toBe("Code entered"),
      );
      expect(lines()).toContain(
        "Go back to the tab where you asked for the code. You can close this " +
          "tab.",
      );
      expect(taken).toEqual([code]);
      expect(localStorage.getItem(KEY)).toBeNull();
    });
  }

  for (const code of ["abcd-2345", "abcd23"]) {
    it(`shows ${code} where none took it, as the record waits`, async () => {
      const { lines, text } = open(code);
      await vi.waitFor(() =>
        expect(document.querySelector("h1")?.textContent).toBe("Your code"),
      );
      expect(text()).toContain(`${code} Copy`);
      expect(lines()).toContain(
        "If you asked for the code in another tab of this browser, that tab " +
          "enters the code by itself. Otherwise, enter the code in the app, " +
          "terminal or browser where you asked for the code.",
      );
      const kept = JSON.parse(localStorage.getItem(KEY) ?? "null");
      expect(Object.keys(kept).sort()).toEqual(["at", "code"]);
      expect(kept.code).toBe(code);

      // A tab that loads at a code step later takes it, and the record
      // goes.
      expect(waitingTab()).toEqual([code]);
      expect(localStorage.getItem(KEY)).toBeNull();
    });
  }
});

describe("a tab that waits for a mailed code", () => {
  it("takes the record as it shows again, or sees it change", () => {
    const taken = waitingTab();
    keep("abcd-2345");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(taken).toEqual(["abcd-2345"]);
    expect(localStorage.getItem(KEY)).toBeNull();

    keep("WXYZ23");
    const newValue = localStorage.getItem(KEY);
    window.dispatchEvent(new StorageEvent("storage", { key: KEY, newValue }));
    expect(taken).toEqual(["abcd-2345", "wxyz23"]);
  });

  it("deletes a record older than a code lives, unread", () => {
    keep("abcd-2345", 11 * MINUTE);
    expect(waitingTab(Date.now() - 12 * MINUTE)).toEqual([]);
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it("deletes a record from before its code was mailed, unread", () => {
    keep("abcd-2345", 2 * MINUTE);
    expect(waitingTab(Date.now() - MINUTE)).toEqual([]);
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it("answers the page, once for a code it hears twice", async () => {
    const taken = waitingTab();
    const page = linkPage();
    keep("abcd23");
    page.post("ABCD23");
    await turns();
    window.dispatchEvent(new Event("pageshow"));
    expect(taken).toEqual(["abcd23"]);
    expect(page.heard).toEqual([{ kind: "taken", id: "page" }]);
  });
});

type Awaiting = Extract<SessionView, { kind: "awaiting_code" }>;
const awaiting = (task: Awaiting["task"], password_needed = false) =>
  ({
    kind: "awaiting_code",
    task,
    email: "user@example.com",
    mail_kept: false,
    error: null,
    flow: "flow",
    invite: null,
    invite_months: 0,
    mailed_at: Date.now() - MINUTE,
    password_needed,
  }) satisfies Awaiting;

/** The start screen, awaiting a code as `awaiting` says, or none. */
function startScreen(awaiting: Awaiting | null) {
  return render<ComponentProps<typeof SignedOut>>(SignedOut, {
    page: awaiting?.task ?? "sign_in",
    error: null,
    unfinished: false,
    working: null,
    awaiting,
  });
}

describe("a code step, handed a mailed code", () => {
  for (const task of ["sign_up", "sign_in"] as const) {
    it(`sends it for a ${task}, as the button does`, async () => {
      startScreen(awaiting(task));
      const page = linkPage();
      page.post("ABCD-2345");
      await turns();
      expect(sent).toEqual([
        { kind: "enter_code", code: "abcd-2345", password: null },
      ]);
      expect(page.heard).toEqual([{ kind: "taken", id: "page" }]);
    });
  }

  it("taken up again, waits for the password", async () => {
    const { target, fill } = startScreen(awaiting("sign_in", true));
    const password = ".code-form input[autocomplete=current-password]";
    keep("abcd-2345");
    window.dispatchEvent(new Event("pageshow"));
    const code = target.querySelector<HTMLInputElement>(
      "input[autocomplete=one-time-code]",
    );
    expect(code?.value).toBe("abcd-2345");
    expect(sent).toEqual([]);
    expect(document.activeElement).toBe(target.querySelector(password));

    // With the password in already, it goes at once.
    fill(password, "the password");
    keep("wxyz-2345");
    window.dispatchEvent(new Event("pageshow"));
    expect(sent).toEqual([
      { kind: "enter_code", code: "wxyz-2345", password: "the password" },
    ]);
  });

  it("is none on a sign-in's form, which leaves the record", async () => {
    startScreen(null);
    const page = linkPage();
    keep("abcd-2345");
    page.post("abcd-2345");
    await turns();
    expect(sent).toEqual([]);
    expect(page.heard).toEqual([]);
    expect(localStorage.getItem(KEY)).not.toBeNull();
  });
});

describe("Settings' email dialog, handed a mailed code", () => {
  const NEW = "new@example.com";
  const account = {
    number: "1234 567 894",
    email: null,
    email_refused: false,
    changing_password: false,
    deletion: null,
    email_change: null,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  } as AccountView;
  const change: EmailChange = {
    kind: "awaiting_code",
    email: NEW,
    mail_kept: false,
    error: null,
  };

  /** The dialog, awaiting the code mailed to the address sent from it. */
  function awaitingDialog() {
    const { target, click, fill, set } = render(SettingsPage, {
      account,
      ondelete: () => {},
    });
    click("Add");
    fill("dialog input[type=email]", NEW);
    target.querySelector<HTMLFormElement>("dialog form")?.requestSubmit();
    set({ account: { ...account, email_change: change } });
    const dialog = target.querySelector("dialog");
    const code = dialog?.querySelector<HTMLInputElement>(
      "input[autocomplete=one-time-code]",
    );
    return { dialog, code };
  }

  it("fills the field, and puts the cursor in the password", async () => {
    const { dialog, code } = awaitingDialog();
    const page = linkPage();
    page.post("abcd-2345");
    await turns();
    expect(code?.value).toBe("abcd-2345");
    expect(document.activeElement).toBe(
      dialog?.querySelector("input[autocomplete=current-password]"),
    );
    expect(page.heard).toEqual([{ kind: "taken", id: "page" }]);
    expect(sent).toEqual([{ kind: "set_email", email: NEW }]);
  });

  it("takes a record only from since the address was sent", () => {
    keep("abcd-2345", 1000);
    const { code } = awaitingDialog();
    expect(code?.value).toBe("");
    expect(localStorage.getItem(KEY)).toBeNull();

    keep("wxyz-2345");
    window.dispatchEvent(new Event("pageshow"));
    expect(code?.value).toBe("wxyz-2345");
  });
});
