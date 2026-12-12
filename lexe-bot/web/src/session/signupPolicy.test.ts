// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client, SignupPolicy } from "../../wasm/lexe_bot_wasm.js";
import type { ClientKind } from "../lib/client";
import { router } from "../lib/router.svelte";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import SignedOut from "./SignedOut.svelte";

const kind = vi.hoisted(() => ({ value: "dev" as ClientKind }));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  get clientKind() {
    return kind.value;
  },
  checkPassword: () => null,
}));

const fetch = vi.fn<typeof globalThis.fetch>();
vi.stubGlobal("fetch", fetch);

const signupPolicy = vi.fn<() => Promise<SignupPolicy>>();
const sent: { kind: string; invite?: string | null }[] = [];
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
  signupPolicy,
} as unknown as Client);
afterEach(() => {
  sent.length = 0;
  signupPolicy.mockReset();
  fetch.mockReset();
  kind.value = "dev";
});

const INVITE_ONLY = "lexe.bot is invite-only for now.";
const HAVE = "I have an invite code";
const JOIN = "Join the waiting list";

/** The sign-up, at `path`, once lexe.bot has answered `policy`. */
async function signUp(policy: () => Promise<SignupPolicy>, path = "/sign-up") {
  signupPolicy.mockImplementation(policy);
  history.replaceState(null, "", path);
  const page = render(SignedOut, {
    page: "sign_up",
    error: null,
    unfinished: false,
    working: null,
  });
  await turns();
  flushSync();
  const form = () => page.target.querySelector("form:not([hidden])");
  const inviteField = () =>
    page.target.querySelector<HTMLInputElement>("input.mono");
  return { ...page, form, inviteField };
}

const says = (policy: SignupPolicy) => async () => policy;

describe("the sign-up, by lexe.bot's policy", () => {
  it("offers an invite or the waiting list where one is needed", async () => {
    const { form, lines, text } = await signUp(says("invite_only"));
    expect(signupPolicy).toHaveBeenCalled();
    expect(lines()).toContain(INVITE_ONLY);
    expect(text()).toContain(HAVE);
    expect(text()).toContain(JOIN);
    expect(form()).toBeNull();
  });

  it("shows the form with the code's field for one who has an invite", async () => {
    const { click, form, inviteField, lines } = await signUp(
      says("invite_only"),
    );
    click(HAVE);
    expect(form()).not.toBeNull();
    expect(inviteField()).not.toBeNull();
    expect(lines()).toContain(`No invite? ${JOIN}`);
    await turns(1);
    expect(document.activeElement?.getAttribute("type")).toBe("email");
  });

  it("goes to the waiting list's page", async () => {
    const { click } = await signUp(says("invite_only"));
    click(JOIN);
    expect(router.path).toBe("/waitlist");
  });

  it("shows today's form where sign-up is open", async () => {
    const { form, inviteField, text } = await signUp(says("open"));
    expect(form()).not.toBeNull();
    expect(inviteField()).toBeNull();
    expect(text()).not.toContain(JOIN);
  });

  it("shows today's form if lexe.bot can't say", async () => {
    const { form, inviteField, text } = await signUp(async () => {
      throw { kind: "network", message: "Offline" };
    });
    expect(form()).not.toBeNull();
    expect(inviteField()).toBeNull();
    expect(text()).not.toContain(JOIN);
  });

  it("fills in the code of an invite's link, and clears it from the address", async () => {
    const { form, inviteField, submit, click } = await signUp(
      says("invite_only"),
      "/sign-up#K7QM-2XPA-9RTD-4HNC",
    );
    expect(location.hash).toBe("");
    expect(form()).not.toBeNull();
    expect(inviteField()?.value).toBe("K7QM-2XPA-9RTD-4HNC");
    click("Sign up without an email");
    submit();
    await turns();
    expect(sent.at(-1)).toMatchObject({
      kind: "sign_up",
      invite: "K7QM-2XPA-9RTD-4HNC",
    });
  });

  it("takes an invite's link opened over the sign-up", async () => {
    const { form, inviteField } = await signUp(says("invite_only"));
    history.replaceState(null, "", "/sign-up#pasted-code");
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    flushSync();
    expect(location.hash).toBe("");
    expect(form()).not.toBeNull();
    expect(inviteField()?.value).toBe("pasted-code");
  });

  it("leaves staging's form as it was where its gate gives an invite", async () => {
    kind.value = "staging";
    fetch.mockImplementation(async () => Response.json({ code: "gate-code" }));
    const { form, inviteField, text } = await signUp(says("invite_only"));
    expect(form()).not.toBeNull();
    expect(inviteField()).toBeNull();
    expect(text()).toContain("Your invite code is gate-code");
  });

  it("offers staging's choice where its gate gives none", async () => {
    kind.value = "staging";
    fetch.mockImplementation(async () => new Response(null, { status: 403 }));
    const { click, form, inviteField, lines } = await signUp(
      says("invite_only"),
    );
    expect(form()).toBeNull();
    click(HAVE);
    expect(inviteField()).not.toBeNull();
    expect(lines()).toContain(INVITE_ONLY);
  });
});
