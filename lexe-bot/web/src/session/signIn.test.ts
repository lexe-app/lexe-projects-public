// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client } from "../../wasm/lexe_bot_wasm.js";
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

const NAME = "input[autocomplete=username]";

function signIn() {
  const page = render(SignedOut, {
    page: "sign_in",
    error: null,
    unfinished: false,
    working: null,
  });
  /** Signs in as `name`, with a password. */
  const send = (name: string) => {
    page.fill(NAME, name);
    page.fill("input[autocomplete=current-password]", "a password");
    page.submit();
  };
  return { ...page, send };
}

describe("signing in", () => {
  it("takes an email or an account number in one field", () => {
    const { target } = signIn();
    const name = target.querySelector(NAME);
    expect(
      document.querySelector(`label[for="${name?.id}"]`)?.textContent,
    ).toBe("Email or account number");
    expect(name?.getAttribute("inputmode")).toBe("email");
    expect(name?.getAttribute("autocapitalize")).toBe("none");
    expect(target.querySelectorAll("input:not([type=password])")).toHaveLength(
      1,
    );
  });

  it("sends an email as typed", () => {
    const { send } = signIn();
    send("User@Example.com");
    expect(sent).toEqual([
      { kind: "sign_in", name: "User@Example.com", password: "a password" },
    ]);
  });

  it("sends a number, and leaves it, bare", () => {
    const { target, send } = signIn();
    send("1234 567 894");
    expect(sent).toEqual([
      { kind: "sign_in", name: "1234567894", password: "a password" },
    ]);
    expect(target.querySelector<HTMLInputElement>(NAME)?.value).toBe(
      "1234567894",
    );
  });

  it("says by the field why the name was refused", () => {
    const { target, send, set } = signIn();
    send("1234 567 849");
    const message = "That isn't a lexe.bot account number: check it for a typo";
    set({ error: { kind: "account_number", message } });
    const name = target.querySelector(NAME);
    expect(name?.getAttribute("aria-invalid")).toBe("true");
    const note = name?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(note)?.textContent).toBe(message);
  });
});
