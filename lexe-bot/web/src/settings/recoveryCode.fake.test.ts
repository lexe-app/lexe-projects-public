// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RecoveryChange } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

describe("replacing the recovery code on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 5 });

  /** The fake, signed in, and its account's replacement of the code. */
  async function start() {
    const fake = await startFake("signed_in");
    const ready = () => fake.views.session?.kind === "ready";
    await until(() => expect(ready()).toBe(true));
    const change = (): RecoveryChange | null => {
      const session = fake.views.session;
      return session?.kind === "ready" ? session.account.recovery_change : null;
    };
    const replace = (password: string) =>
      fake.dispatch({ kind: "replace_recovery_code", password });
    return { ...fake, change, replace };
  }

  it("refuses a wrong password", { timeout: 30_000 }, async () => {
    const { change, replace, dispatch } = await start();
    replace("wrong password");
    await until(() => expect(change()?.kind).toBe("stretching"));
    await until(() => expect(change()?.kind).toBe("refused"));
    expect(change()).toEqual({
      kind: "refused",
      error: { kind: "bad_login", message: "Wrong password" },
    });
    dispatch({ kind: "cancel_recovery_code" });
    await until(() => expect(change()).toBeNull());
  });

  it("shows a code of 8 groups, which saving sends", {
    timeout: 30_000,
  }, async () => {
    const { change, replace, dispatch } = await start();
    replace("the password");
    await until(() => expect(change()?.kind).toBe("showing"));
    const shown = change();
    const code = shown?.kind === "showing" ? shown.code : "";
    expect(code).toMatch(/^([0-9A-Z]{4}-){7}[0-9A-Z]{4}$/);

    dispatch({ kind: "recovery_code_saved" });
    await until(() => expect(change()).toEqual({ kind: "sending", code }));
    await until(() => expect(change()).toBeNull());
  });

  it("drops the code on cancel", { timeout: 30_000 }, async () => {
    const { change, replace, dispatch } = await start();
    replace("the password");
    await until(() => expect(change()?.kind).toBe("showing"));
    dispatch({ kind: "cancel_recovery_code" });
    await until(() => expect(change()).toBeNull());
  });
});
