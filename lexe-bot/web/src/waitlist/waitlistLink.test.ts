// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client } from "../../wasm/lexe_bot_wasm.js";
import { router } from "../lib/router.svelte";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import WaitlistLink from "./WaitlistLink.svelte";

const confirmWaitlist = vi.fn<(token: string) => Promise<void>>();
const leaveWaitlist = vi.fn<(token: string) => Promise<void>>();
connect({
  subscribe() {},
  dispatch() {},
  confirmWaitlist,
  leaveWaitlist,
} as unknown as Client);
afterEach(() => {
  confirmWaitlist.mockReset();
  leaveWaitlist.mockReset();
});

const GONE = {
  kind: "link_gone",
  message: "This link has expired or was already used",
};

/** The page of the link to `path`, whose token is `token`, once followed. */
async function open(purpose: "confirm" | "leave", token = "a-token") {
  history.replaceState(null, "", `/waitlist/${purpose}#${token}`);
  const page = render(WaitlistLink, { purpose });
  await turns();
  page.set({});
  return page;
}

describe("a waiting list mail's link", () => {
  it("confirms the address's place, and clears the token at once", async () => {
    confirmWaitlist.mockResolvedValue();
    const { lines, text } = await open("confirm");
    expect(location.hash).toBe("");
    expect(confirmWaitlist).toHaveBeenCalledWith("a-token");
    expect(text()).toContain("You're on the waiting list");
    expect(lines()).toContain("We'll mail you an invite when there is room.");
  });

  it("says a lapsed confirm link works for an hour, and leads to a new one", async () => {
    confirmWaitlist.mockRejectedValue(GONE);
    const { click, text } = await open("confirm");
    expect(text()).toContain("This link no longer works");
    expect(text()).toContain("A link to confirm your place works for an hour.");
    click("Join again");
    expect(router.path).toBe("/waitlist");
  });

  it("takes the address off the list", async () => {
    leaveWaitlist.mockResolvedValue();
    const { text } = await open("leave");
    expect(leaveWaitlist).toHaveBeenCalledWith("a-token");
    expect(text()).toContain("You're off the waiting list");
    expect(text()).toContain("We've taken your address off the list");
  });

  it("says an address off the list already is off it", async () => {
    leaveWaitlist.mockRejectedValue(GONE);
    const { text } = await open("leave");
    expect(text()).toContain("You're off the waiting list");
    expect(text()).toContain("Your address was already off the list.");
  });

  it("tries again after a failure", async () => {
    leaveWaitlist.mockRejectedValueOnce({
      kind: "network",
      message: "Offline",
    });
    leaveWaitlist.mockResolvedValueOnce();
    const { click, text } = await open("leave");
    expect(text()).toContain("Couldn't take you off the list");
    expect(text()).toContain("Offline");
    click("Try again");
    await turns();
    expect(leaveWaitlist).toHaveBeenNthCalledWith(2, "a-token");
    expect(text()).toContain("We've taken your address off the list");
  });

  it("asks for the link again if it opened without its token", async () => {
    history.replaceState(null, "", "/waitlist/confirm");
    const { text } = render(WaitlistLink, { purpose: "confirm" });
    expect(text()).toContain("Open the link again");
    expect(confirmWaitlist).not.toHaveBeenCalled();
  });
});
