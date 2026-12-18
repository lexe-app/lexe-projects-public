// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client, ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { router } from "../lib/router.svelte";
import { connect } from "../lib/views.svelte";
import SignedOut from "../session/SignedOut.svelte";
import { render } from "../test/mount.svelte";
import AskReset from "./AskReset.svelte";

const askReset = vi.fn<(email: string) => Promise<void>>();
connect({ subscribe() {}, dispatch() {}, askReset } as unknown as Client);
afterEach(() => askReset.mockReset());

const MAILED =
  "If an account has this address, we've mailed a link to the address.";

/** Asks for the mail to `email`, once lexe.bot has answered. */
async function ask(email: string) {
  const page = render(AskReset, {});
  page.fill("input[type=email]", email);
  page.submit();
  await vi.waitFor(() => expect(askReset).toHaveBeenCalled());
  await new Promise((resolve) => setTimeout(resolve));
  return page;
}

describe("asking for the mail that resets an account", () => {
  it("is offered under the recovery code's form", () => {
    const { click } = render(SignedOut, {
      page: "recover",
      error: null,
      unfinished: false,
      working: null,
    });
    click("Reset by email");
    expect(router.path).toBe("/recover/email");
  });

  it("answers alike whatever the address", async () => {
    askReset.mockResolvedValue();
    const { text } = await ask(" user@example.com ");
    expect(askReset).toHaveBeenCalledWith("user@example.com");
    expect(text()).toContain(MAILED);
  });

  it("says by the field why the address was refused", async () => {
    const error: ErrorView = { kind: "email", message: "Check the email" };
    askReset.mockRejectedValue(error);
    const { target, text } = await ask("user@");
    const field = target.querySelector("input[type=email]");
    expect(field?.getAttribute("aria-invalid")).toBe("true");
    const note = field?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(note)?.textContent).toBe("Check the email");
    expect(text()).not.toContain(MAILED);
  });

  it.each<ErrorView["kind"]>(["rate_limited", "network"])(
    "shows a refusal by %s above the form",
    async (kind) => {
      const message = "Not now";
      askReset.mockRejectedValue({ kind, message });
      const { target, text } = await ask("user@example.com");
      expect(target.querySelector("[role=alert]")?.textContent).toContain(
        message,
      );
      expect(text()).not.toContain(MAILED);
    },
  );

  it("forgets the answer once the address changes", async () => {
    askReset.mockResolvedValue();
    const { text, fill } = await ask("user@example.com");
    fill("input[type=email]", "other@example.com");
    expect(text()).not.toContain(MAILED);
  });

  it("leads back to the other ways in", () => {
    const { click } = render(AskReset, {});
    click("Use the code instead");
    expect(router.path).toBe("/recover");
    click("Sign in");
    expect(router.path).toBe("/sign-in");
  });
});
