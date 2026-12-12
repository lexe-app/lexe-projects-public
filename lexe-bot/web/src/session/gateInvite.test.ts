// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client } from "../../wasm/lexe_bot_wasm.js";
import type { ClientKind } from "../lib/client";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import SignedOut from "./SignedOut.svelte";

const kind = vi.hoisted(() => ({ value: "staging" as ClientKind }));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  get clientKind() {
    return kind.value;
  },
  checkPassword: () => null,
}));
const copied = vi.hoisted(() => [] as string[]);
vi.mock("../ui/clipboard", () => ({
  copyWithToast: (text: string) => copied.push(text),
}));

const fetch = vi.fn<typeof globalThis.fetch>();
vi.stubGlobal("fetch", fetch);

const sent: { kind: string; invite?: string | null }[] = [];
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
} as unknown as Client);
afterEach(() => {
  sent.length = 0;
  copied.length = 0;
  fetch.mockReset();
  kind.value = "staging";
  vi.restoreAllMocks();
});

const CODE = "lexe-gate-invite";
const LINE = `Signing up in the desktop or mobile app? Your invite code is ${CODE}`;
const BUILDS =
  "Get the app for Android or a Mac with Apple silicon from lexe.bot " +
  "staging on GitHub.";

/** The sign-up, on a server whose gate answers `answer`. */
async function signUp(answer: () => Promise<Response>) {
  fetch.mockImplementation(answer);
  const page = render(SignedOut, {
    page: "sign_up",
    error: null,
    unfinished: false,
    working: null,
  });
  await turns();
  flushSync();
  /** Sends the form without an email, once the core has it. */
  const send = async () => {
    page.click("Sign up without an email");
    page.submit();
    await turns();
  };
  return { ...page, send };
}

const gives = (code: string) => async () => Response.json({ code });
// With a code, which only a 200 may give.
const answers = (status: number) => async () =>
  Response.json({ code: "not-an-invite" }, { status });

describe("staging's invite, from its gate", () => {
  it("is asked for as the sign-up shows, and fills it in", async () => {
    const { lines, text, send } = await signUp(gives(CODE));
    expect(fetch).toHaveBeenCalledWith("/gate/invite", { method: "POST" });
    expect(text()).not.toContain("Invite code");
    expect(lines()).toContain(LINE);
    await send();
    expect(sent.at(-1)).toMatchObject({ kind: "sign_up", invite: CODE });
  });

  it("comes with a link to staging's app builds", async () => {
    const { lines, target } = await signUp(gives(CODE));
    expect(lines()).toEqual(expect.arrayContaining([BUILDS, LINE]));
    const link = target.querySelector<HTMLAnchorElement>(".app-invite a");
    expect(link?.getAttribute("href")).toBe(
      "https://github.com/lexe-app/lexe-projects/releases/tag/lexe-bot-staging",
    );
    expect(link?.textContent?.trim()).toBe("lexe.bot staging");
  });

  it("is copied for the apps", async () => {
    const { target } = await signUp(gives(CODE));
    const copy = target.querySelector<HTMLButtonElement>(
      "[aria-label='Copy your invite code']",
    );
    copy?.click();
    expect(copied).toEqual([CODE]);
  });

  for (const [why, answer] of [
    ["no gate here", answers(404)],
    ["a revoked invite", answers(403)],
    ["no answer", () => Promise.reject(new TypeError("Failed to fetch"))],
  ] as const) {
    it(`gives way to the field, with ${why}`, async () => {
      const { fill, lines, text, send } = await signUp(answer);
      expect(text()).toContain("Invite code");
      expect(lines()).not.toContain(expect.stringContaining("Your invite"));
      expect(lines()).not.toContain(BUILDS);
      fill("input[autocomplete=off]", " typed-invite ");
      await send();
      expect(sent.at(-1)).toMatchObject({
        kind: "sign_up",
        invite: "typed-invite",
      });
    });
  }

  it("sends none, with no gate and none typed", async () => {
    const { send } = await signUp(answers(404));
    await send();
    expect(sent.at(-1)).toMatchObject({ kind: "sign_up", invite: null });
  });

  it("is asked for again on sending, if the gate gave none", async () => {
    const { send } = await signUp(answers(503));
    fetch.mockImplementation(gives(CODE));
    await send();
    expect(sent.at(-1)).toMatchObject({ kind: "sign_up", invite: CODE });
  });

  it("logs nothing of the code", async () => {
    const logs = (["log", "info", "warn", "error", "debug"] as const).map(
      (level) => vi.spyOn(console, level),
    );
    const { send } = await signUp(gives(CODE));
    await send();
    const said = logs.flatMap((log) => log.mock.calls.flat().map(String));
    expect(said.join(" ")).not.toContain(CODE);
  });

  it("is not asked for off staging", async () => {
    kind.value = "dev";
    const { lines, text } = await signUp(gives(CODE));
    expect(fetch).not.toHaveBeenCalled();
    expect(text()).not.toContain("Invite code");
    expect(lines()).not.toContain(LINE);
    expect(lines()).not.toContain(BUILDS);
  });

  it("shows nothing for the apps on the sign-in", async () => {
    fetch.mockImplementation(gives(CODE));
    const { lines } = render(SignedOut, {
      page: "sign_in",
      error: null,
      unfinished: false,
      working: null,
    });
    await turns();
    flushSync();
    expect(lines()).not.toContain(BUILDS);
    expect(lines()).not.toContain(LINE);
  });
});
