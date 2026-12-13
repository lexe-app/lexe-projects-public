// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import AccountNumber from "./AccountNumber.svelte";
import { bareAccountNumber, signInName } from "./accountNumber";

describe("an account number", () => {
  it("leaves the page bare", () => {
    expect(bareAccountNumber("1234 567 894")).toBe("1234567894");
  });

  it("shows grouped, with no spaces to copy", () => {
    const { target } = render(AccountNumber, { number: "1234 567 894" });
    const shown = target.querySelector(".account-number")!;
    // One word, which a screen reader reads as one number.
    expect(shown.textContent).toBe("1234567894");
    const groups = [...shown.children].map((group) => group.textContent);
    expect(groups).toEqual(["1234", "567", "894"]);
  });
});

describe("the name a password manager files a password by", () => {
  const account = (email: string | null) =>
    ({ number: "1234 567 894", email, model_consent: true }) as AccountView;

  it("is the email, which signs in", () => {
    expect(signInName(account("user@example.com"))).toBe("user@example.com");
  });

  it("is the bare number, without one", () => {
    expect(signInName(account(null))).toBe("1234567894");
  });
});
