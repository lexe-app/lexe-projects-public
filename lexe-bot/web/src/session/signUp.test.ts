// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client, ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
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

const TYPED = "a made-up password";

function signUp(error: ErrorView | null = null) {
  const page = render(SignedOut, {
    page: "sign_up",
    error,
    unfinished: false,
    working: null,
  });
  /** Types the password in both its fields. */
  const fillPasswords = () => {
    const fields = page.target.querySelectorAll<HTMLInputElement>(
      "input[autocomplete=new-password]",
    );
    for (const field of fields) {
      field.value = TYPED;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }
    flushSync();
  };
  return { ...page, fillPasswords };
}

describe("signing up with an email", () => {
  it("is the form that shows first", () => {
    const { target, lines, text } = signUp();
    expect(target.querySelector("h1")?.textContent).toBe("Create your account");
    expect(lines()).toContain(
      "Your password encrypts everything, so choose a strong password. " +
        "Nobody at lexe.bot can read your password or recover what the " +
        "password encrypts.",
    );
    expect(lines()).toContain(
      "You sign in with this address, and get your receipts there.",
    );
    // What a reset by email keeps waits behind its question.
    const lose = target.querySelector("details")!;
    expect(lose.open).toBe(false);
    expect(lose.querySelector("summary")?.textContent).toBe(
      "What if I lose my password?",
    );
    lose.open = true;
    expect(lines()).toContain(
      "Your recovery code, which you get next, lets you set a new password. " +
        "If you lose the password and the code, a link mailed to this " +
        "address can reset your account. You then keep the account number, " +
        "plan and credits, but lose the chats and files. Anyone who can read " +
        "that mailbox can reset your account too.",
    );
    expect(target.querySelector("label")?.textContent?.trim()).toBe("Email");
    expect(target.querySelector("button[type=submit]")?.textContent).toBe(
      "Continue",
    );
    expect(text()).toContain("Sign up without an email");
  });

  it("files the email as the password's name", () => {
    const { target } = signUp();
    const fields = [...target.querySelectorAll("input")];
    const email = target.querySelector<HTMLInputElement>("input[type=email]");
    expect(email?.getAttribute("autocomplete")).toBe("username");
    // Before the password, where password managers look for it.
    expect(email && fields.indexOf(email)).toBe(0);
  });

  it("sends the email with the sign-up", () => {
    const { fill, fillPasswords, submit } = signUp();
    fill("input[type=email]", " new@example.com ");
    fillPasswords();
    submit();
    expect(sent).toEqual([
      {
        kind: "sign_up",
        password: TYPED,
        email: "new@example.com",
        invite: null,
      },
    ]);
  });

  it("says by the field why the email was refused", () => {
    const { target, set, submit } = signUp();
    submit();
    set({ error: { kind: "email", message: "Not an email address" } });
    const email = target.querySelector("input[type=email]");
    expect(email?.getAttribute("aria-invalid")).toBe("true");
    const note = email?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(note)?.textContent).toBe(
      "Not an email address",
    );
    expect(target.querySelector("[role=alert]")).toBeNull();
  });

  it("keeps the email when an invite is refused first", () => {
    const { target, fill, fillPasswords, submit, set, text } = signUp();
    fill("input[type=email]", "new@example.com");
    fillPasswords();
    submit();
    set({
      error: { kind: "invite", message: "Sign-up needs a valid invite code" },
    });
    expect(
      target.querySelector<HTMLInputElement>("input[type=email]")?.value,
    ).toBe("new@example.com");
    expect(text()).toContain("Invite code");
    expect(text()).toContain("Sign-up needs a valid invite code");
  });
});

describe("signing up without an email", () => {
  it("is a link away, and back", () => {
    const { target, click, lines, text } = signUp();
    click("Sign up without an email");
    expect(target.querySelector("input[type=email]")).toBeNull();
    expect(lines()).toContain(
      "You don't need an email or phone number. You'll sign in with an " +
        "account number we give you, and your password, which encrypts " +
        "everything.",
    );
    expect(target.querySelector("button[type=submit]")?.textContent).toBe(
      "Create account",
    );
    click("Sign up with an email");
    expect(target.querySelector("input[type=email]")).not.toBeNull();
    expect(text()).toContain("Sign up without an email");
  });

  it("keeps what was typed in either form", () => {
    const { target, click, fill, fillPasswords } = signUp();
    fill("input[type=email]", "new@example.com");
    fillPasswords();
    click("Sign up without an email");
    const password = target.querySelector<HTMLInputElement>(
      "input[autocomplete=new-password]",
    );
    expect(password?.value).toBe(TYPED);
    click("Sign up with an email");
    expect(
      target.querySelector<HTMLInputElement>("input[type=email]")?.value,
    ).toBe("new@example.com");
  });

  it("sends no email, even one typed in the other form", () => {
    const { click, fill, fillPasswords, submit } = signUp();
    fill("input[type=email]", "new@example.com");
    click("Sign up without an email");
    fillPasswords();
    submit();
    expect(sent).toEqual([
      { kind: "sign_up", password: TYPED, email: null, invite: null },
    ]);
  });

  it("shows no error that was about the email", () => {
    const { target, click, submit, set } = signUp();
    submit();
    set({ error: { kind: "email", message: "Not an email address" } });
    click("Sign up without an email");
    expect(target.textContent).not.toContain("Not an email address");
  });
});

describe("the agreement under the sign-up's button", () => {
  it("links the Terms and the Privacy Policy, with an email or without", () => {
    const { target, click, control, lines } = signUp();
    for (const other of ["Sign up without an email", "Sign up with an email"]) {
      expect(lines()).toContain(
        "By creating an account you agree to the Terms and the Privacy " +
          "Policy.",
      );
      const links = ["Terms", "Privacy Policy"].map((name) => {
        const link = control(name) as HTMLAnchorElement;
        return [link.href, link.target, link.rel];
      });
      expect(links).toEqual([
        ["https://lexe.bot/terms", "_blank", "noreferrer"],
        ["https://lexe.bot/privacy", "_blank", "noreferrer"],
      ]);
      expect(control("Terms").closest("p")?.previousElementSibling).toBe(
        target.querySelector("button[type=submit]"),
      );
      click(other);
    }
  });

  it("isn't on the sign-in form", () => {
    const { text } = render(SignedOut, {
      page: "sign_in",
      error: null,
      unfinished: false,
      working: null,
    });
    expect(text()).toContain("Sign in");
    expect(text()).not.toContain("agree");
  });
});
