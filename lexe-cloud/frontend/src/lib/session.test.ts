import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "./api";
import { deriveUserKey } from "./keys";
import { bearer, forget, session, signIn, signUp } from "./session.svelte";

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  auth: vi.fn(),
  signup: vi.fn(),
}));

const auth = vi.mocked(api.auth);
const signup = vi.mocked(api.signup);

/** A root secret: `byte`, 32 times. */
const rootSecret = (byte: number) => new Uint8Array(32).fill(byte);
const NOT_FOUND = new api.ApiError(404, 100, "Not found");
/** A token minted at 0, for 10 minutes. */
const TOKEN = { token: "t", expires_at: 600 };

describe("a refused sign-in", () => {
  beforeEach(() => {
    vi.useFakeTimers({ now: 0 });
    vi.stubGlobal("localStorage", {
      getItem: () => null,
      setItem: () => {},
      removeItem: () => {},
    });
    forget();
    auth.mockReset();
    signup.mockReset();
    session.key = deriveUserKey(rootSecret(1));
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("stands for 30 s, without a request", async () => {
    auth.mockRejectedValue(NOT_FOUND);
    await expect(bearer()).rejects.toBe(NOT_FOUND);
    vi.advanceTimersByTime(29_999);
    await expect(bearer()).rejects.toBe(NOT_FOUND);
    expect(auth).toHaveBeenCalledTimes(1);

    vi.advanceTimersByTime(1);
    auth.mockResolvedValue(TOKEN);
    await expect(bearer()).resolves.toBe("t");
    expect(auth).toHaveBeenCalledTimes(2);
  });

  it("stands for its key alone, until the device forgets it", async () => {
    auth.mockRejectedValueOnce(NOT_FOUND).mockResolvedValue(TOKEN);
    await expect(bearer()).rejects.toBe(NOT_FOUND);
    session.key = deriveUserKey(rootSecret(2));
    await expect(bearer()).resolves.toBe("t");
    expect(auth).toHaveBeenCalledTimes(2);

    auth.mockReset();
    auth.mockRejectedValueOnce(NOT_FOUND).mockResolvedValue(TOKEN);
    session.key = deriveUserKey(rootSecret(3));
    await expect(bearer()).rejects.toBe(NOT_FOUND);
    forget();
    session.key = deriveUserKey(rootSecret(3));
    await expect(bearer()).resolves.toBe("t");
    expect(auth).toHaveBeenCalledTimes(2);
  });

  it("of a key with no account ends at its signup", async () => {
    auth.mockRejectedValueOnce(NOT_FOUND).mockResolvedValue(TOKEN);
    expect(await signIn(rootSecret(1))).toBe(false);
    const account = { user_pk: session.key!.userPk } as api.Account;
    signup.mockResolvedValue(account);
    expect(await signUp(rootSecret(1), null)).toBe(account);
    await expect(bearer()).resolves.toBe("t");
    expect(auth).toHaveBeenCalledTimes(2);
  });

  it("isn't one when the site fails, or can't be reached", async () => {
    const failed = new api.ApiError(500, undefined);
    const unreachable = new TypeError("Failed to fetch");
    auth
      .mockRejectedValueOnce(failed)
      .mockRejectedValueOnce(unreachable)
      .mockResolvedValue(TOKEN);
    await expect(bearer()).rejects.toBe(failed);
    await expect(bearer()).rejects.toBe(unreachable);
    await expect(bearer()).resolves.toBe("t");
    expect(auth).toHaveBeenCalledTimes(3);
  });
});
