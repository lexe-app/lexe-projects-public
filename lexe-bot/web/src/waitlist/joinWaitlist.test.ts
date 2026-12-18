// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client, ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { router } from "../lib/router.svelte";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import JoinWaitlist from "./JoinWaitlist.svelte";

const joinWaitlist = vi.fn<(email: string) => Promise<void>>();
connect({ subscribe() {}, dispatch() {}, joinWaitlist } as unknown as Client);
afterEach(() => joinWaitlist.mockReset());

const MAILED = "Check your mail to confirm your place.";

/** Joins `email`, once lexe.bot has answered. */
async function join(email: string) {
  const page = render(JoinWaitlist, {});
  page.fill("input[type=email]", email);
  page.submit();
  await vi.waitFor(() => expect(joinWaitlist).toHaveBeenCalled());
  await new Promise((resolve) => setTimeout(resolve));
  return page;
}

describe("joining the waiting list", () => {
  it("answers alike whatever the address, and says how long the link works", async () => {
    joinWaitlist.mockResolvedValue();
    const { lines } = await join(" user@example.com ");
    expect(joinWaitlist).toHaveBeenCalledWith("user@example.com");
    expect(lines()).toContain(
      `${MAILED} The link in the mail works for an hour.`,
    );
  });

  it("says by the field why the address was refused", async () => {
    const error: ErrorView = { kind: "email", message: "Check the email" };
    joinWaitlist.mockRejectedValue(error);
    const { target, text } = await join("user@");
    const field = target.querySelector("input[type=email]");
    expect(field?.getAttribute("aria-invalid")).toBe("true");
    const note = field?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(note)?.textContent).toBe("Check the email");
    expect(text()).not.toContain(MAILED);
  });

  it.each<ErrorView["kind"]>(["rate_limited", "network"])(
    "shows a refusal by %s above the form",
    async (kind) => {
      const message = "The waiting list is full for now. Try again tomorrow.";
      joinWaitlist.mockRejectedValue({ kind, message });
      const { target, text } = await join("user@example.com");
      expect(target.querySelector("[role=alert]")?.textContent).toContain(
        message,
      );
      expect(text()).not.toContain(MAILED);
    },
  );

  it("leads to the sign-up where it is open", async () => {
    const message = "Sign-up is open, so there's no waiting list.";
    joinWaitlist.mockRejectedValue({ kind: "signup_open", message });
    const { click, target } = await join("user@example.com");
    expect(target.querySelector("[role=alert]")?.textContent).toContain(
      message,
    );
    click("Create an account");
    expect(router.path).toBe("/sign-up");
  });

  it("forgets the answer once the address changes", async () => {
    joinWaitlist.mockResolvedValue();
    const { text, fill } = await join("user@example.com");
    fill("input[type=email]", "other@example.com");
    expect(text()).not.toContain(MAILED);
  });

  it("leads back to the ways in", () => {
    const { click } = render(JoinWaitlist, {});
    click("Sign up");
    expect(router.path).toBe("/sign-up");
    click("Sign in");
    expect(router.path).toBe("/sign-in");
  });
});
