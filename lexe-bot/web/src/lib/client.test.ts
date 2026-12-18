import { afterEach, describe, expect, it, vi } from "vitest";
import { deviceName } from "./client";

// The clients' core, as `makeClient` calls it: each constructor says which
// client it made.
const wasm = vi.hoisted(() => ({
  default: async () => {},
  checkPassword: () => null,
  creditWords: () => "",
  dollarWords: () => "",
  topUpCreditWords: () => "",
  qrCode: () => null,
  countries: () => [],
  zoneView: () => null,
  trashNote: () => "",
  Client: {
    dev: vi.fn(() => "dev"),
    staging: vi.fn(() => "staging"),
    prod: vi.fn(() => "prod"),
    fake: vi.fn((scenario: string) => `fake ${scenario}`),
  },
}));
vi.mock("../../wasm/lexe_bot_wasm.js", () => wasm);

/**
 * The client that a page makes at `search`, under Vite's dev server or
 * built, running the client its build names, if any.
 */
async function made(build: { dev: boolean; client?: string }, search: string) {
  vi.resetModules();
  vi.stubEnv("DEV", build.dev);
  if (build.client) vi.stubEnv("VITE_LEXE_BOT_CLIENT", build.client);
  vi.stubGlobal("location", { origin: "https://app.lexe.bot", search });
  vi.spyOn(console, "info").mockImplementation(() => {});
  const { makeClient } = await import("./client");
  return makeClient();
}

describe("makeClient", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("runs the client the build names, whatever the page asks", async () => {
    for (const client of ["staging", "prod"]) {
      const build = { dev: false, client };
      expect(await made(build, "?fake=signed_in")).toBe(client);
    }
    expect(wasm.Client.fake).not.toHaveBeenCalled();
  });

  it("starts the fake as the page asks, under Vite's dev server", async () => {
    expect(await made({ dev: true }, "")).toBe("fake signed_out");
    expect(await made({ dev: true }, "?signed-in")).toBe("fake signed_in");
    const offline = "?fake=sync_offline";
    expect(await made({ dev: true }, offline)).toBe("fake sync_offline");
  });

  it("starts a built fake signed out, whatever the page asks", async () => {
    const fake = { dev: false, client: "fake" };
    expect(await made(fake, "?fake=signed_in")).toBe("fake signed_out");
  });

  it("refuses a scenario the fake doesn't have", async () => {
    await expect(made({ dev: true }, "?fake=toString")).rejects.toMatchObject({
      scenario: "toString",
    });
    expect(wasm.Client.fake).not.toHaveBeenCalled();
  });
});

describe("deviceName", () => {
  it("names the browser and the system", () => {
    const mac =
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 " +
      "(KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";
    expect(deviceName(mac)).toBe("Chrome on macOS");
    const linux =
      "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
    expect(deviceName(linux)).toBe("Firefox on Linux");
    const iphone =
      "Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) " +
      "AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Mobile/15E148 " +
      "Safari/604.1";
    expect(deviceName(iphone)).toBe("Safari on iPhone");
    const edge =
      "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 " +
      "(KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36 Edg/156.0.0.0";
    expect(deviceName(edge)).toBe("Edge on Windows");
  });

  it("says what it can of one it doesn't know", () => {
    expect(deviceName("curl/8.0")).toBe("A browser");
  });
});
