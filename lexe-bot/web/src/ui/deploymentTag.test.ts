// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { version } from "../../package.json";
import type { AccountView, Client } from "../../wasm/lexe_bot_wasm.js";
import type { ClientKind } from "../lib/client";
import { appName } from "../lib/deployment";
import { connect, views } from "../lib/views.svelte";
import Sidebar from "../main/Sidebar.svelte";
import SignedOut from "../session/SignedOut.svelte";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import DeploymentTag from "./DeploymentTag.svelte";

// The build's client, which each test names.
const build = vi.hoisted(() => ({ kind: "staging" as ClientKind }));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  get clientKind() {
    return build.kind;
  },
  checkPassword: () => null,
}));

connect({ subscribe() {}, dispatch() {} } as unknown as Client);

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("the wordmark's tag", () => {
  it("names a test deployment, and nothing else", () => {
    const tags: Record<ClientKind, string | null> = {
      fake: null,
      demo: null,
      dev: "Dev",
      staging: "Staging",
      prod: null,
    };
    for (const [kind, tag] of Object.entries(tags)) {
      build.kind = kind as ClientKind;
      const { target } = render(DeploymentTag, {});
      expect(words(target.querySelector(".deployment-tag")) ?? null).toBe(tag);
      expect(appName(build.kind)).toBe(tag ? `lexe.bot ${tag}` : "lexe.bot");
      target.remove();
    }
  });

  it("comes with the release on staging alone", () => {
    const kinds: ClientKind[] = ["fake", "demo", "dev", "staging", "prod"];
    for (const kind of kinds) {
      build.kind = kind;
      const { target } = render(DeploymentTag, {});
      expect(words(target.querySelector(".release")) ?? null).toBe(
        kind === "staging" ? version : null,
      );
      if (kind === "prod") expect(words(target)).toBe("");
      target.remove();
    }
  });

  it("follows the name at the sidebar's head", () => {
    build.kind = "staging";
    views.homes = [];
    views.credits = creditsView(null);
    const account = {
      number: "1234 567 894",
      email: null,
      sync: { state: { kind: "live" } },
      file_cache: "mb100",
      model_consent: true,
    } as unknown as AccountView;
    const { target } = render(Sidebar, {
      account,
      current: null,
      page: "other",
      onnavigate: () => {},
    });
    expect(words(target.querySelector(".head .wordmark"))).toBe(
      `lexe.bot Staging ${version}`,
    );
  });

  it("follows the name on a signed-out page", () => {
    build.kind = "staging";
    const { target } = render(SignedOut, {
      page: "sign_in",
      error: null,
      unfinished: false,
      working: null,
    });
    expect(words(target.querySelector(".brand .wordmark"))).toBe(
      `lexe.bot Staging ${version}`,
    );
  });
});
