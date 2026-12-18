// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { render } from "../test/mount.svelte";
import RecoveryCode from "./RecoveryCode.svelte";

const copied = vi.hoisted(() => [] as string[]);
vi.mock("../ui/clipboard", () => ({
  copyWithToast: (text: string) => copied.push(text),
}));
const sent = vi.hoisted(() => [] as { kind: string }[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: { kind: string }) => sent.push(intent),
}));
afterEach(() => {
  copied.length = 0;
  sent.length = 0;
  vi.restoreAllMocks();
});

const CODE = "a made-up code";

/** The screen for an account with `email`, or none; what it copies. */
function show(email: string | null, password = "") {
  const page = render(RecoveryCode, {
    account: "1234 567 894",
    code: CODE,
    email,
    password,
  });
  page.click("Copy");
  return { ...page, copiedText: copied[0] };
}

/** What Download saves, and the file's name. */
async function download(click: (name: string) => void) {
  let file: Blob | undefined;
  vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => {
    file = blob as Blob;
    return "blob:kit";
  });
  vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  const save = vi.spyOn(HTMLAnchorElement.prototype, "click");
  save.mockImplementation(() => {});
  click("Download");
  const link = save.mock.contexts[0] as HTMLAnchorElement;
  return { text: await file?.text(), name: link.download };
}

describe("an account with an email", () => {
  it("shows the code alone", () => {
    const { target, text } = show("new@example.com");
    expect(
      [...target.querySelectorAll("dt")].map((dt) => dt.textContent),
    ).toEqual(["Recovery code"]);
    expect(text()).not.toContain("1234");
    expect(text()).not.toContain("You sign in with your account number");
  });

  it("copies the code alone, and downloads what to sign in with", async () => {
    const { click, copiedText } = show("new@example.com");
    expect(copiedText).toBe(CODE);
    expect(await download(click)).toEqual({
      text: [
        "lexe.bot recovery code",
        "",
        `Recovery code: ${CODE}`,
        "",
        "This code lets you back into your account if you forget your " +
          "password. Anyone who has the code can read your chats. Keep the " +
          "code somewhere safe, such as a password manager. If you lose the " +
          "code, or someone else may have seen the code, make a new code in " +
          "Settings.",
        "",
        "You sign in with new@example.com and your password, or with your " +
          "account number, 1234567894.",
        "",
      ].join("\n"),
      name: "lexe-bot-recovery-code-1234567894.txt",
    });
  });

  it("leaves the password to the sign-up's form", () => {
    const { target } = show("new@example.com", "a password");
    expect(target.querySelector("input[type=password]")).toBeNull();
  });
});

describe("an account without an email", () => {
  it("shows its number with the code, and says it signs in with it", () => {
    const { target, lines } = show(null);
    expect(
      [...target.querySelectorAll("dt")].map((dt) => dt.textContent),
    ).toEqual(["Account number", "Recovery code"]);
    expect(target.querySelector("dd.account")?.textContent).toBe("1234567894");
    expect(lines()).toContain(
      "You sign in with your account number and your password.",
    );
  });

  it("copies the code alone, and downloads the bare number with it", async () => {
    const { click, copiedText } = show(null);
    expect(copiedText).toBe(CODE);
    expect(await download(click)).toEqual({
      text: [
        "lexe.bot recovery code",
        "",
        "Account number: 1234567894",
        `Recovery code:  ${CODE}`,
        "",
        "You sign in with your account number and your password. The " +
          "recovery code lets you back in if you forget your password. " +
          "Anyone who has the code can read your chats. Keep the number and " +
          "the code somewhere safe, such as a password manager. If you lose " +
          "the code, or someone else may have seen the code, make a new code " +
          "in Settings.",
        "",
      ].join("\n"),
      name: "lexe-bot-recovery-code-1234567894.txt",
    });
  });

  it("hands password managers the number with the password", () => {
    const { target } = show(null, "a password");
    const form = target.querySelector("form");
    const name = form?.querySelector<HTMLInputElement>(
      "input[autocomplete=username]",
    );
    const password = form?.querySelector<HTMLInputElement>(
      "input[autocomplete=new-password]",
    );
    expect(name?.value).toBe("1234567894");
    expect(password?.value).toBe("a password");
  });
});

it("leaves out the number's line for an email not yet read", () => {
  const { lines } = render(RecoveryCode, {
    account: "1234 567 894",
    code: CODE,
    email: null,
    hasEmail: true,
  });
  expect(lines()).not.toContain(
    "You sign in with your account number and your password.",
  );
});

it("goes on once the code is saved", () => {
  const { target } = show(null);
  const done = target.querySelector<HTMLButtonElement>("[type=submit]");
  expect(done?.disabled).toBe(true);
  target.querySelector<HTMLInputElement>("input[type=checkbox]")?.click();
  flushSync();
  done?.click();
  expect(sent).toEqual([{ kind: "recovery_code_saved" }]);
});
