// @vitest-environment happy-dom
import { type Component, flushSync } from "svelte";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  ErrorView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
  checkPassword: () => null,
}));

const TYPED = "a made-up password";
const signedOut = (error: unknown) =>
  ({ kind: "signed_out", error, sign_up_unfinished: false }) as SessionView;
const DELETED = signedOut({
  kind: "account_deleted",
  message: "Your account was deleted.",
});

// The app, its session set by hand, its intents kept.
let App: Component;
let views: { session: SessionView | null };
let navigate: (path: string, options: { replace: boolean }) => void;
const sent: { kind: string }[] = [];
const channels: BroadcastChannel[] = [];
beforeAll(async () => {
  history.replaceState(null, "", "/");
  App = (await import("../App.svelte")).default;
  navigate = (await import("../lib/router.svelte")).navigate;
  const app = await import("../lib/views.svelte");
  views = app.views;
  const dispatch = (intent: { kind: string }) => sent.push(intent);
  app.connect({ subscribe() {}, dispatch } as unknown as Client);
});
afterEach(() => {
  navigate("/", { replace: true });
  sent.length = 0;
  for (const channel of channels.splice(0)) channel.close();
});

const READY = {
  kind: "ready",
  account: {
    number: "1234 567 894",
    email: null,
    email_refused: false,
    changing_password: false,
    deletion: null,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  } as AccountView,
} as SessionView;

/** Signs out, as the core does once asked. */
function signOut() {
  views.session = {
    kind: "working",
    task: "sign_out",
    step: "clearing",
    steps: ["clearing"],
  };
  flushSync();
  views.session = signedOut(null);
  flushSync();
}

/** The app as `session` shows it. */
function show(session: SessionView) {
  views.session = session;
  return render(App, {});
}

/** Types `value` in each of the shown form's fields that `selector` names. */
function fill(target: HTMLElement, selector: string, value: string) {
  const form = "form:not([hidden])";
  for (const field of target.querySelectorAll<HTMLInputElement>(
    `${form} ${selector}`,
  )) {
    field.value = value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }
  flushSync();
}

/** The values of the shown form's fields. */
const values = (target: HTMLElement) =>
  [...target.querySelectorAll<HTMLInputElement>("form:not([hidden]) input")]
    .filter((field) => field.type !== "hidden")
    .map((field) => field.value);

const DELETED_THERE: ErrorView = {
  kind: "account_deleted",
  message: "This account was deleted.",
};
const RESET: ErrorView = {
  kind: "account_reset",
  message:
    "This account was reset on Nov 24. Sign in with the account's new " +
    "password.",
};

/** Another tab, which tells this one that the account is gone. */
async function goneElsewhere(notice: ErrorView) {
  const channel = new BroadcastChannel("lexe-bot:account-gone");
  channels.push(channel);
  channel.postMessage({ notice });
  await turns();
  flushSync();
}

describe("once the account is deleted", () => {
  it("shows the start screen, with a plain notice", () => {
    const { target, text } = show(DELETED);
    expect(text()).toContain("Create your account");
    const notice = target.querySelector("[role=note]");
    expect(notice?.textContent).toBe("Your account was deleted.");
    expect(notice?.classList).not.toContain("callout");
    expect(target.querySelector("[role=alert]")).toBeNull();
    // Above the headline.
    expect(notice?.nextElementSibling?.tagName).toBe("H1");
  });

  it("says a recovery found the account deleted, as a notice", () => {
    const { target, click } = show(DELETED);
    click("Sign in");
    click("Use your recovery code");
    fill(target, "input.mono", "a made-up code");
    fill(target, "input[autocomplete=new-password]", TYPED);
    target.querySelector("form")!.requestSubmit();
    expect(sent.at(-1)?.kind).toBe("recover");

    views.session = signedOut({
      kind: "account_deleted",
      message: "This account was deleted.",
    });
    flushSync();
    const notice = target.querySelector("[role=note]");
    expect(notice?.textContent).toBe("This account was deleted.");
    expect(notice?.classList).not.toContain("callout");
    expect(target.querySelector("[role=alert]")).toBeNull();
  });

  it("empties the forms once a recovery finds it deleted", () => {
    const { target, click } = show(signedOut(null));
    fill(target, "input[type=email]", "user@example.com");
    click("Sign in");
    fill(target, "input[autocomplete=username]", "1234 567 894");
    click("Use your recovery code");
    fill(target, "input.mono", "a made-up code");
    fill(target, "input[autocomplete=new-password]", TYPED);
    target.querySelector("form")!.requestSubmit();
    expect(sent.at(-1)?.kind).toBe("recover");

    views.session = {
      kind: "working",
      task: "recover",
      step: "contacting",
      steps: ["contacting"],
    };
    flushSync();
    views.session = signedOut({
      kind: "account_deleted",
      message: "This account was deleted.",
    });
    flushSync();
    expect(values(target)).toEqual(["", "", ""]);
    click("Sign in");
    expect(values(target)).toEqual(["", ""]);
    click("Create an account");
    expect(values(target)).toEqual(["", "", ""]);
  });

  it("keeps what was typed since, as the same error comes again", () => {
    const { target, click } = show(signedOut(null));
    click("Sign in");
    click("Use your recovery code");
    fill(target, "input.mono", "a made-up code");
    target.querySelector("form")!.requestSubmit();
    const deleted = {
      kind: "account_deleted",
      message: "This account was deleted.",
    };
    views.session = signedOut(deleted);
    flushSync();
    expect(values(target)).toEqual(["", "", ""]);

    fill(target, "input.mono", "another code");
    views.session = signedOut({ ...deleted });
    flushSync();
    expect(values(target)).toEqual(["another code", "", ""]);
  });

  it("drops the notice once the user moves to another form", () => {
    const { target, click, text } = show(DELETED);
    click("Sign in");
    expect(text()).toContain("Email or account number");
    expect(target.querySelector("[role=note]")).toBeNull();
  });

  it("says it as a notice even after a form was sent", () => {
    const { target } = show(signedOut(null));
    target.querySelector("form")!.requestSubmit();
    expect(sent.at(-1)?.kind).toBe("sign_up");
    views.session = DELETED;
    flushSync();
    expect(target.querySelector("[role=note]")?.textContent).toBe(
      "Your account was deleted.",
    );
    expect(target.querySelector("[role=alert]")).toBeNull();
  });

  it("leaves nothing of the account on screen", () => {
    const { text } = show(READY);
    expect(text()).toContain("1234567894");
    views.session = DELETED;
    flushSync();
    expect(text()).not.toContain("1234567894");
  });

  it("shows another tab's deletion, not that it's open there", async () => {
    const { text } = show({ kind: "open_elsewhere", error: null });
    expect(text()).toContain("lexe.bot is open in another tab");
    await goneElsewhere(DELETED_THERE);
    expect(text()).toContain("Create your account");
    expect(text()).toContain("This account was deleted.");
    expect(text()).not.toContain("lexe.bot is open in another tab");
  });

  it("takes the account from the other tab to send a form", async () => {
    const { target, text } = show({ kind: "open_elsewhere", error: null });
    await goneElsewhere(DELETED_THERE);
    const fields = target.querySelectorAll<HTMLInputElement>(
      "input[autocomplete=new-password]",
    );
    for (const field of fields) {
      field.value = TYPED;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }
    flushSync();
    target.querySelector("form")!.requestSubmit();
    flushSync();
    expect(sent).toEqual([{ kind: "use_here" }]);

    // The form stays, as typed, while this tab takes the account.
    views.session = { kind: "starting" };
    flushSync();
    expect(sent).toEqual([{ kind: "use_here" }]);
    expect(text()).toContain("Create your account");
    expect(fields[0].isConnected).toBe(true);
    views.session = signedOut(null);
    flushSync();
    expect(sent).toEqual([
      { kind: "use_here" },
      { kind: "sign_up", password: TYPED, email: "", invite: null },
    ]);
    expect(text()).toContain("This account was deleted.");
  });
});

describe("the address, once the account is gone", () => {
  it("is the start screen's own, once deleted here", () => {
    navigate("/settings", { replace: true });
    show(READY);
    views.session = DELETED;
    flushSync();
    expect(location.pathname).toBe("/");
  });

  it("is the sign-in page, once signed out", () => {
    navigate("/credits", { replace: true });
    const { text } = show(READY);
    signOut();
    expect(location.pathname).toBe("/sign-in");
    expect(text()).toContain("Email or account number");
  });

  it("is the sign-in page, once signed out where it opened locked", () => {
    const { text } = show({
      kind: "locked",
      account: "1234 567 894",
      error: null,
      keep_unlocked: true,
    });
    expect(text()).toContain("Unlock lexe.bot");
    signOut();
    expect(location.pathname).toBe("/sign-in");
    expect(text()).toContain("Email or account number");
  });

  it("is the start screen's own, once deleted in another tab", async () => {
    navigate("/settings", { replace: true });
    show({ kind: "open_elsewhere", error: null });
    await goneElsewhere(DELETED_THERE);
    expect(location.pathname).toBe("/");
  });

  it("is the sign-in page, once reset elsewhere", () => {
    navigate("/settings", { replace: true });
    const { target, text } = show(READY);
    views.session = signedOut(RESET);
    flushSync();
    expect(location.pathname).toBe("/sign-in");
    expect(text()).toContain("Email or account number");
    const notice = target.querySelector("[role=note]");
    expect(notice?.textContent).toBe(RESET.message);
    expect(notice?.nextElementSibling?.tagName).toBe("H1");
  });

  it("is the sign-in page once, as another tab says so", async () => {
    const { click, text } = show({ kind: "open_elsewhere", error: null });
    await goneElsewhere(RESET);
    expect(location.pathname).toBe("/sign-in");
    expect(text()).toContain(RESET.message);
    click("Create an account");
    expect(location.pathname).toBe("/sign-up");
  });

  it("stays an account's page that opened signed out", () => {
    navigate("/settings", { replace: true });
    show(signedOut(null));
    flushSync();
    expect(location.pathname).toBe("/settings");
  });
});
