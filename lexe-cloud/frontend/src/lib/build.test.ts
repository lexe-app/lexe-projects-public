import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  build,
  checkBuild,
  entryScript,
  reloadIfOutdated,
} from "./build.svelte";

/** `/app` as the backend serves a production build, and as Vite serves it. */
const BUILT = (entry: string) =>
  `<!doctype html><html lang="en"><head><meta charset="UTF-8" />
    <script type="module" crossorigin src="${entry}"></script>
    <link rel="stylesheet" crossorigin href="/assets/index-aD-njz1N.css">
  </head><body><div id="root"></div></body></html>`;
const DEV = `<head><script type="module" src="/@vite/client"></script></head>
  <body><div id="root"></div><script type="module" src="/src/main.ts"></script></body>`;

const LOADED = "/assets/index-C-sp_cB8.js";

/** A fetch of `/app` that answers `status` with `body`. */
const answers =
  (body: string, status = 200) =>
  async () =>
    new Response(body, { status });

describe("the old-build check", () => {
  beforeEach(() => {
    build.outdated = false;
  });

  it("finds a page's entry script", () => {
    expect(entryScript(BUILT(LOADED))).toBe(LOADED);
    expect(entryScript(DEV)).toBe("/@vite/client");
    expect(entryScript("<html><body>No scripts</body></html>")).toBeNull();
  });

  it("marks the tab outdated once /app serves another build", async () => {
    await checkBuild(LOADED, answers(BUILT(LOADED)));
    expect(build.outdated).toBe(false);
    await checkBuild(LOADED, answers(BUILT("/assets/index-Dz9_x2Qa.js")));
    expect(build.outdated).toBe(true);
  });

  it("has a second check wait for the one under way", async () => {
    let answer = (_: Response) => {};
    const first = checkBuild(
      LOADED,
      () => new Promise<Response>((resolve) => (answer = resolve)),
    );
    const second = checkBuild(LOADED, answers(BUILT(LOADED)));
    answer(new Response(BUILT("/assets/index-Dz9_x2Qa.js")));
    await second;
    expect(build.outdated).toBe(true);
    await first;
  });

  it("knows nothing new from a server that doesn't answer", async () => {
    await checkBuild(LOADED, answers("Bad gateway", 502));
    await checkBuild(LOADED, async () => {
      throw new TypeError("Failed to fetch");
    });
    expect(build.outdated).toBe(false);
  });
});

describe("the reload for a part of the build the server no longer has", () => {
  beforeEach(() => {
    build.outdated = false;
  });

  /** A tab's session storage, and its reloads. */
  function tab() {
    const stored = new Map<string, string>();
    const reloaded = {
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => void stored.set(key, value),
    };
    const reloads: string[] = [];
    return { reloaded, reloads, reload: () => reloads.push("reload") };
  }

  it("reloads a tab on an earlier build, once", async () => {
    const { reloaded, reloads, reload } = tab();
    const newer = answers(BUILT("/assets/index-Dz9_x2Qa.js"));
    void reloadIfOutdated(LOADED, newer, reloaded, reload);
    await vi.waitFor(() => expect(reloads).toEqual(["reload"]));

    // Should the reload bring the same build back, it won't reload again.
    build.outdated = false;
    await reloadIfOutdated(LOADED, newer, reloaded, reload);
    expect(reloads).toEqual(["reload"]);
  });

  it("leaves a tab on the server's build as it is", async () => {
    const { reloaded, reloads, reload } = tab();
    await reloadIfOutdated(LOADED, answers(BUILT(LOADED)), reloaded, reload);
    await reloadIfOutdated(LOADED, answers("Down", 502), reloaded, reload);
    expect(reloads).toEqual([]);
  });
});
