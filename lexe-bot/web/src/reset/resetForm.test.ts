// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  Client,
  ErrorView,
  LinkView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import ResetForm from "./ResetForm.svelte";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  checkPassword: () => null,
}));

const sent: { kind: string }[] = [];
const reset = vi.fn<(token: string, password: string) => Promise<void>>();
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
  reset,
} as unknown as Client);
afterEach(() => {
  sent.length = 0;
  reset.mockReset();
  views.session = null;
});

const LINK: LinkView = {
  purpose: "reset",
  account: "1234 567 894",
  expires_at: Date.now() / 1000 + 3600,
  renewal: null,
};
const OTHER = "This browser is signed in to account 1111222333.";

function signedIn(number: string): SessionView {
  return { kind: "ready", account: { number } } as unknown as SessionView;
}

function become(session: SessionView) {
  views.session = session;
  flushSync();
}

/** The form, its new password typed twice. */
function resetForm() {
  const ongone = vi.fn();
  const page = render(ResetForm, { token: "a-token", link: LINK, ongone });
  page.fill("input[autocomplete=new-password]", "a password");
  const confirm = page.target.querySelectorAll("input[type=password]")[1];
  (confirm as HTMLInputElement).value = "a password";
  confirm.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  return { ...page, ongone };
}

/** Until what the form sent has reached the client, and its answer it. */
const settled = () => new Promise((resolve) => setTimeout(resolve));

describe("the reset form", () => {
  it("says this browser keeps its account", () => {
    become(signedIn(LINK.account));
    const { text } = resetForm();
    expect(text()).toContain("This browser is signed in to this account.");
    expect(text()).not.toContain(OTHER);
  });

  it("says another account here is signed out, losing nothing", async () => {
    become(signedIn("1111 222 333"));
    const { text, submit } = resetForm();
    expect(text()).toContain(
      `${OTHER} The reset signs this browser out of that account, and that ` +
        "account loses nothing.",
    );
    reset.mockResolvedValue();
    submit();
    await settled();
    expect(reset).toHaveBeenCalledWith("a-token", "a password");
  });

  it("takes the account from another tab before it resets", async () => {
    become({ kind: "open_elsewhere", error: null });
    const { submit } = resetForm();
    reset.mockResolvedValue();
    submit();
    expect(sent).toEqual([{ kind: "use_here" }]);
    expect(reset).not.toHaveBeenCalled();
    become({
      kind: "signed_out",
      error: null,
      sign_up_unfinished: false,
      keep_unlocked: true,
    });
    await settled();
    expect(reset).toHaveBeenCalledWith("a-token", "a password");
  });

  it("waits to reset once another tab's account shows here", async () => {
    become({ kind: "open_elsewhere", error: null });
    const { submit, text } = resetForm();
    submit();
    become(signedIn("1111 222 333"));
    await settled();
    expect(reset).not.toHaveBeenCalled();
    expect(text()).toContain(OTHER);
    reset.mockResolvedValue();
    submit();
    await settled();
    expect(reset).toHaveBeenCalled();
  });

  it("says by the field why the password was refused", async () => {
    become(signedIn(LINK.account));
    const { submit, target } = resetForm();
    const error: ErrorView = { kind: "password", message: "Too short" };
    reset.mockRejectedValue(error);
    submit();
    await settled();
    flushSync();
    const field = target.querySelector("input[aria-invalid=true]");
    const note = field?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(note)?.textContent).toBe("Too short");
  });

  it("hands on a link found dead as it was used", async () => {
    become(signedIn(LINK.account));
    const { submit, ongone } = resetForm();
    const error: ErrorView = { kind: "link_gone", message: "Gone" };
    reset.mockRejectedValue(error);
    submit();
    await settled();
    expect(ongone).toHaveBeenCalledWith(error);
  });
});
