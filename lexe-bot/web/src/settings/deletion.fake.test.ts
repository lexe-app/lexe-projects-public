// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { deletedLines, deletingLine } from "./deletion";

describe("deleting the account on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 5 });

  /** The fake, signed in, with every line its deletion said, in order. */
  async function start(scenario: FakeScenario) {
    const fake = await startFake(scenario);
    const ready = () => fake.views.session?.kind === "ready";
    await until(() => expect(ready() && fake.views.credits).toBeTruthy());
    const said: (string | null)[] = [];
    const watch = setInterval(() => {
      const session = fake.views.session;
      const line =
        session?.kind === "ready"
          ? deletingLine(session.account.deletion)
          : null;
      if (line && said.at(-1) !== line) said.push(line);
    }, 1);
    const deletion = () => {
      const session = fake.views.session as SessionView;
      return session.kind === "ready" ? session.account.deletion : null;
    };
    const remove = (password: string) =>
      fake.dispatch({ kind: "delete_account", password });
    const lines = () => deletedLines(fake.views.homes, fake.views.credits);
    const stop = () => clearInterval(watch);
    return { ...fake, said, deletion, remove, lines, stop };
  }

  it("lists what a signed-in account loses", { timeout: 30_000 }, async () => {
    const { lines } = await start("signed_in");
    expect(lines()).toEqual([
      "Your chats and routines, on every device.",
      "Cloud's computer and every file on that computer.",
      "lexe.bot on your own computers stops working. The files on those " +
        "computers stay.",
      expect.stringMatching(
        /^Your balance of [\d,]+ credits, which isn't refunded\.$/,
      ),
      expect.stringMatching(
        /^The rest of your plan, paid until \w+ \d+(, \d+)?, which isn't refunded\.$/,
      ),
      "Your saved payment method, and the plan's renewal.",
    ]);
  });

  it("lists a connected wallet", { timeout: 30_000 }, async () => {
    const { lines } = await start("wallet_connected");
    expect(lines()).toContain(
      "lexe.bot's connection to your wallet. Revoke the connection in your " +
        "wallet too.",
    );
    expect(lines()).not.toContain(
      "Your saved payment method, and the plan's renewal.",
    );
  });

  it("refuses a wrong password", { timeout: 30_000 }, async () => {
    const { views, said, deletion, remove, dispatch, stop } =
      await start("signed_in");
    remove("wrong password");
    await until(() => expect(deletion()?.kind).toBe("refused"));
    stop();
    // lexe.bot, asked to delete, finds the password wrong.
    expect(said).toEqual(["Checking your password…", "Deleting your account…"]);
    expect(deletion()).toEqual({
      kind: "refused",
      error: { kind: "bad_login", message: "Wrong password" },
    });
    dispatch({ kind: "dismiss_account_deletion" });
    await until(() => expect(deletion()).toBeNull());
    expect(views.session?.kind).toBe("ready");
  });

  it("refuses while a payment is under way", { timeout: 30_000 }, async () => {
    const { deletion, remove } = await start("delete_payment_pending");
    remove("a made-up password");
    await until(() => expect(deletion()?.kind).toBe("refused"));
    expect(deletion()).toEqual({
      kind: "refused",
      error: {
        kind: "other",
        message: "A payment is under way. Try again in a few minutes.",
      },
    });
  });

  it("deletes, then signs out", { timeout: 30_000 }, async () => {
    const { views, said, remove, stop } = await start("signed_in");
    remove("a made-up password");
    await until(() => expect(views.session?.kind).toBe("signed_out"));
    stop();
    expect(said).toEqual(["Checking your password…", "Deleting your account…"]);
    expect(views.session).toMatchObject({
      error: { kind: "account_deleted", message: "Your account was deleted." },
    });
  });

  it("signs out once deleted elsewhere", { timeout: 30_000 }, async () => {
    const { views } = await start("deleted_elsewhere");
    await until(() => expect(views.session?.kind).toBe("signed_out"));
    expect(views.session).toMatchObject({
      error: { kind: "account_deleted", message: "This account was deleted." },
    });
  });
});
