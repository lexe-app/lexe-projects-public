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
    demo: vi.fn(
      (_base: string, _stories?: string, _startIndex?: number) => "demo",
    ),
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
async function made(
  build: { dev: boolean; client?: string },
  search: string,
  pathname = "/",
) {
  vi.resetModules();
  vi.stubEnv("DEV", build.dev);
  if (build.client) vi.stubEnv("VITE_LEXE_BOT_CLIENT", build.client);
  vi.stubGlobal("location", { origin: "http://127.0.0.1", pathname, search });
  vi.spyOn(console, "info").mockImplementation(() => {});
  const { makeClient } = await import("./client");
  return makeClient();
}

describe("makeClient", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    vi.clearAllMocks();
  });

  it("runs the client the build names, whatever the page asks", async () => {
    for (const client of ["demo", "staging", "prod"]) {
      const build = { dev: false, client };
      expect(await made(build, "?fake=signed_in")).toBe(client);
    }
    expect(wasm.Client.fake).not.toHaveBeenCalled();
  });

  it("uses only the story index in a demo build", async () => {
    const build = { dev: false, client: "demo" };
    const base = "http://127.0.0.1/tapes";
    expect(await made(build, "?fake=toString&story=2")).toBe("demo");
    expect(wasm.Client.demo).toHaveBeenLastCalledWith(base, undefined, 2);
    expect(await made(build, "?story=0")).toBe("demo");
    expect(wasm.Client.demo).toHaveBeenLastCalledWith(base, undefined, 0);
    expect(wasm.Client.fake).not.toHaveBeenCalled();
  });

  it("ignores story indices on routes away from the demo entry", async () => {
    const build = { dev: false, client: "demo" };
    expect(await made(build, "?story=1", "/files")).toBe("demo");
    expect(wasm.Client.demo).toHaveBeenLastCalledWith(
      "http://127.0.0.1/tapes",
      undefined,
    );
  });

  it.each(["", "00", "-1", "1.5", "4294967296", "1%0A", "1&story=0", "%2Fetc"])(
    "passes no start index for an invalid story value (%s)",
    async (value) => {
      const build = { dev: false, client: "demo" };
      expect(await made(build, `?story=${value}`)).toBe("demo");
      expect(wasm.Client.demo).toHaveBeenLastCalledWith(
        "http://127.0.0.1/tapes",
        undefined,
      );
    },
  );

  it("starts the fake as the page asks, under Vite's dev server", async () => {
    expect(await made({ dev: true }, "")).toBe("fake signed_out");
    expect(await made({ dev: true }, "?signed-in")).toBe("fake signed_in");
    const offline = "?fake=sync_offline";
    expect(await made({ dev: true }, offline)).toBe("fake sync_offline");
  });

  it("uses the built stories even when DEV is true", async () => {
    const fetch = vi.fn();
    vi.stubGlobal("fetch", fetch);
    const build = { dev: true, client: "demo" };
    const base = "http://127.0.0.1/tapes";
    expect(await made(build, "?fake=signed_in")).toBe("demo");
    expect(wasm.Client.demo).toHaveBeenLastCalledWith(base, undefined);
    vi.stubEnv("LEXE_BOT_DEMO_STORIES", "[]");
    expect(await made(build, "")).toBe("demo");
    expect(wasm.Client.demo).toHaveBeenLastCalledWith(base, "[]");
    expect(fetch).not.toHaveBeenCalled();
  });

  it("reads the local story list only for the served demo", async () => {
    vi.stubEnv("LEXE_BOT_DEMO_MANIFEST", "/tapes/stories.json");
    const fetch = vi.fn(async () => new Response("[]"));
    vi.stubGlobal("fetch", fetch);
    expect(await made({ dev: true }, "?fake=signed_in")).toBe("fake signed_in");
    expect(fetch).not.toHaveBeenCalled();
    expect(await made({ dev: true }, "?fake=demo&story=1")).toBe("demo");
    const base = "http://127.0.0.1/tapes";
    expect(fetch).toHaveBeenCalledWith("/tapes/stories.json");
    expect(wasm.Client.demo).toHaveBeenCalledWith(base, "[]");
  });

  it("keeps a broken story list out of other fake scenarios", async () => {
    vi.stubEnv("LEXE_BOT_DEMO_MANIFEST", "/tapes/stories.json");
    vi.stubGlobal("fetch", async () => new Response(null, { status: 500 }));
    await expect(made({ dev: true }, "?fake=demo")).rejects.toThrow(
      "Could not load demo stories.json",
    );
    expect(wasm.Client.demo).not.toHaveBeenCalled();
    expect(await made({ dev: true }, "")).toBe("fake signed_out");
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
