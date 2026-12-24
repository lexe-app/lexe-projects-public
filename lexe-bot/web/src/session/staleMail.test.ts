// @vitest-environment happy-dom
import type { ComponentProps } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  EmailChange,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import SettingsPage from "../settings/SettingsPage.svelte";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import SignedOut from "./SignedOut.svelte";

// A dev server's client, whose mail box shows each mail it kept.
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  checkPassword: () => null,
  clientKind: "dev",
}));

const fetch = vi.fn<typeof globalThis.fetch>();
vi.stubGlobal("fetch", fetch);
beforeEach(() => {
  fetch.mockImplementation(async (url) => {
    const to = new URL(String(url), location.href).searchParams.get("to");
    return Response.json({ subject: `Code for ${to}`, text: "1234-5678" });
  });
});
afterEach(() => fetch.mockReset());

connect({ subscribe() {}, dispatch() {} } as unknown as Client);

type Awaiting = Extract<SessionView, { kind: "awaiting_code" }>;
type Props = ComponentProps<typeof SignedOut>;
/** What the note says of a server that kept the mail. */
const KEPT = "Mail to this address is kept here, not sent.";

const awaiting = (
  task: Awaiting["task"],
  email: string,
  mail_kept = true,
): Awaiting => ({
  kind: "awaiting_code",
  task,
  email,
  mail_kept,
  error: null,
  flow: "flow",
  invite: null,
  invite_months: 0,
  mailed_at: 0,
  password_needed: false,
});

/**
 * The forms, as the session awaits a code for `task` mailed to `email`,
 * whose mail the server kept unless `mail_kept` is false.
 */
function codeScreen(task: Awaiting["task"], email: string, mail_kept = true) {
  return render<Props>(SignedOut, {
    page: task,
    error: null,
    unfinished: false,
    working: null,
    awaiting: awaiting(task, email, mail_kept),
  });
}

/** Opens the mail box, and expects the mail to `email` in it. */
async function showMail(page: ReturnType<typeof render>, email: string) {
  page.click("Show the mail");
  await turns();
  expect(page.lines()).toContain(`Code for ${email}`);
}

/** Whether the mail box is as it starts, its mail not yet asked for. */
function startsOver(page: ReturnType<typeof render>) {
  expect(page.text()).toContain(KEPT);
  expect(page.text()).toContain("Show the mail");
  expect(page.text()).not.toContain("Code for");
}

describe("the mail box of a code screen", () => {
  it("is missing for mail the server sent", () => {
    const page = codeScreen("sign_in", "user@example.com", false);
    const sentTo = "Enter the sign-in code we sent to user@example.com.";
    expect(page.text()).toContain(sentTo);
    expect(page.text()).not.toContain(KEPT);
  });

  it("starts over once a new code is asked for", async () => {
    const page = codeScreen("sign_up", "new@example.com");
    await showMail(page, "new@example.com");
    page.click("Send a new code");
    startsOver(page);
  });

  it("starts over for another email", async () => {
    const page = codeScreen("sign_up", "new@example.com");
    await showMail(page, "new@example.com");
    page.click("Use another email");
    page.set({ awaiting: null });
    page.set({ awaiting: awaiting("sign_up", "other@example.com") });
    startsOver(page);
  });

  it("starts over after going back", async () => {
    const page = codeScreen("sign_in", "user@example.com");
    await showMail(page, "user@example.com");
    page.click("Back");
    page.set({ awaiting: null });
    page.set({ awaiting: awaiting("sign_in", "user@example.com") });
    startsOver(page);
  });
});

describe("the mail box of Settings' email dialog", () => {
  const account = (email_change: EmailChange | null) =>
    ({
      number: "1234 567 894",
      email: null,
      email_refused: false,
      changing_password: false,
      deletion: null,
      email_change,
      sync: { state: { kind: "live" } },
      file_cache: "mb100",
      model_consent: true,
    }) as AccountView;
  const sent = (email: string, mail_kept = true): EmailChange => ({
    kind: "awaiting_code",
    email,
    mail_kept,
    error: null,
  });
  const settings = () =>
    render(SettingsPage, {
      section: "account",
      account: account(null),
      ondelete: () => {},
    });

  it("starts over once a new code is asked for", async () => {
    const page = settings();
    page.click("Add");
    page.set({ account: account(sent("new@example.com")) });
    await showMail(page, "new@example.com");
    page.click("Send a new code");
    startsOver(page);
  });

  it("starts over once it opens again for another address", async () => {
    const page = settings();
    page.click("Add");
    page.set({ account: account(sent("new@example.com")) });
    await showMail(page, "new@example.com");
    page.click("Cancel");
    page.set({ account: account(null) });

    page.click("Add");
    page.set({ account: account(sent("other@example.com")) });
    startsOver(page);
    page.click("Cancel");
    page.set({ account: account(null) });

    // None for mail the server sent.
    page.click("Add");
    page.set({ account: account(sent("user@example.com", false)) });
    expect(page.text()).toContain(
      "Enter the code we sent to user@example.com.",
    );
    expect(page.text()).not.toContain(KEPT);
  });
});
