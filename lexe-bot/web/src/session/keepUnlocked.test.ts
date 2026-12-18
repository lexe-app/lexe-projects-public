// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client } from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import Locked from "./Locked.svelte";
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
afterEach(() => {
  sent.length = 0;
});

const BOX = "label.check input[type=checkbox]";
const WORDS =
  "Keep this browser unlocked Untick this box on a device that isn't yours.";

/** The form at `page`, of a browser whose choice is `keepUnlocked`. */
function signedOut(
  page: "sign_up" | "sign_in" | "recover",
  keepUnlocked: boolean | null,
) {
  return render(SignedOut, {
    page,
    error: null,
    unfinished: false,
    working: null,
    keepUnlocked,
  });
}

/** The unlock form, of a browser whose choice is `keepUnlocked`. */
function locked(keepUnlocked: boolean | null) {
  return render(Locked, {
    account: "1234 567 894",
    error: null,
    working: null,
    keepUnlocked,
  });
}

/** The box's words, and whether it is ticked, if it shows. */
function box(target: HTMLElement) {
  const input = target.querySelector<HTMLInputElement>(BOX);
  const words = input?.closest("label")?.textContent?.replace(/\s+/g, " ");
  return input && { words: words?.trim(), ticked: input.checked };
}

describe("the sign-in form", () => {
  const signIn = (keepUnlocked: boolean | null) => {
    const page = signedOut("sign_in", keepUnlocked);
    const send = () => {
      page.fill("input[autocomplete=username]", "1234567894");
      page.fill("input[autocomplete=current-password]", "a password");
      page.submit();
    };
    return { ...page, send };
  };

  it("keeps the browser unlocked unless unticked", () => {
    const { target, send } = signIn(true);
    expect(box(target)).toEqual({ words: WORDS, ticked: true });
    send();
    expect(sent).toEqual([
      { kind: "sign_in", name: "1234567894", password: "a password" },
    ]);
  });

  it("sends the box unticked ahead of the sign-in", () => {
    const { target, send } = signIn(true);
    target.querySelector<HTMLInputElement>(BOX)?.click();
    send();
    expect(sent).toEqual([
      { kind: "keep_unlocked", keep: false },
      { kind: "sign_in", name: "1234567894", password: "a password" },
    ]);
  });

  it("shows the choice switched off unticked", () => {
    const { target, send } = signIn(false);
    expect(box(target)?.ticked).toBe(false);
    target.querySelector<HTMLInputElement>(BOX)?.click();
    send();
    expect(sent[0]).toEqual({ kind: "keep_unlocked", keep: true });
  });

  it("shows no box where there is no choice", () => {
    const { target, send } = signIn(null);
    expect(box(target)).toBeNull();
    send();
    expect(sent.map((intent) => intent.kind)).toEqual(["sign_in"]);
  });
});

describe("signing up and recovering", () => {
  it("show no box, and follow the choice", () => {
    for (const page of ["sign_up", "recover"] as const) {
      expect(box(signedOut(page, true).target)).toBeNull();
    }
  });
});

describe("the unlock form", () => {
  it("shows the locked account, and the box ticked", () => {
    const { target, lines } = locked(true);
    expect(target.querySelector("h1")?.textContent).toBe("Unlock lexe.bot");
    // The number's groups are spaced by CSS.
    expect(lines()).toContain("Account 1234567894 is locked on this device.");
    expect(box(target)).toEqual({ words: WORDS, ticked: true });
  });

  it("sends the box unticked ahead of the unlock", () => {
    const { target, fill, submit } = locked(true);
    target.querySelector<HTMLInputElement>(BOX)?.click();
    fill("input[autocomplete=current-password]", "a password");
    submit();
    expect(sent).toEqual([
      { kind: "keep_unlocked", keep: false },
      { kind: "unlock", password: "a password" },
    ]);
  });

  it("shows no box where there is no choice", () => {
    const { target, fill, submit } = locked(null);
    expect(box(target)).toBeNull();
    fill("input[autocomplete=current-password]", "a password");
    submit();
    expect(sent).toEqual([{ kind: "unlock", password: "a password" }]);
  });
});
