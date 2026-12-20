import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "./api";
import * as invite from "./invite";
import { deriveUserKey, rootSecretHex } from "./keys";
import {
  bearer,
  forget,
  loadSession,
  session,
  signIn,
  signUp,
} from "./session.svelte";

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  auth: vi.fn(),
  getMe: vi.fn(),
  signup: vi.fn(),
}));
vi.mock("./invite", () => ({ dropInvite: vi.fn(), keptInvite: vi.fn() }));

const auth = vi.mocked(api.auth);
const getMe = vi.mocked(api.getMe);
const signup = vi.mocked(api.signup);
const dropInvite = vi.mocked(invite.dropInvite);
const keptInvite = vi.mocked(invite.keptInvite);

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

describe("an invite the tab keeps", () => {
  /** The root secret this device keeps, if any. */
  let stored: Uint8Array | null = null;
  const account = (byte: number) =>
    ({ user_pk: deriveUserKey(rootSecret(byte)).userPk }) as api.Account;

  beforeEach(() => {
    stored = null;
    vi.stubGlobal("localStorage", {
      getItem: () => stored && rootSecretHex(stored),
      setItem: () => {},
      removeItem: () => {},
    });
    forget();
    for (const mock of [auth, getMe, signup, dropInvite, keptInvite]) {
      mock.mockReset();
    }
    keptInvite.mockReturnValue("code");
    auth.mockResolvedValue(TOKEN);
  });

  afterEach(() => vi.unstubAllGlobals());

  it("goes with a sign-up, which drops it once it succeeds", async () => {
    const refused = new api.ApiError(403, api.ErrorCode.InviteNotValid);
    signup.mockRejectedValueOnce(refused).mockResolvedValue(account(1));
    await expect(signUp(rootSecret(1), null)).rejects.toBe(refused);
    expect(dropInvite).not.toHaveBeenCalled();

    expect(await signUp(rootSecret(1), "a@example.com")).toEqual(account(1));
    const key = deriveUserKey(rootSecret(1));
    expect(signup).toHaveBeenLastCalledWith(key, "a@example.com", "code");
    expect(dropInvite).toHaveBeenCalledTimes(1);
  });

  it("is dropped by a tab signed in to an account", async () => {
    stored = rootSecret(1);
    getMe.mockResolvedValue(account(1));
    await loadSession();
    expect(session.account).toEqual(account(1));
    expect(dropInvite).toHaveBeenCalledTimes(1);
  });

  it("stays in a tab with no account, until it signs in", async () => {
    stored = rootSecret(1);
    auth.mockRejectedValueOnce(NOT_FOUND);
    await loadSession();
    expect(session.account).toBeNull();
    expect(dropInvite).not.toHaveBeenCalled();

    getMe.mockResolvedValue(account(2));
    expect(await signIn(rootSecret(2))).toBe(true);
    expect(dropInvite).toHaveBeenCalledTimes(1);
  });
});
