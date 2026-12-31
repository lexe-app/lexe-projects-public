// @vitest-environment happy-dom
import { expect, it } from "vitest";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import { router } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { activePlan, creditSummary, creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import Sidebar from "./Sidebar.svelte";

it("links to Credits without a balance or plan reminder", () => {
  const account = {
    number: "1234 567 894",
    email: null,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  } as unknown as AccountView;
  const until = Math.floor(Date.now() / 1000) + 3600;
  views.homes = [];
  views.credits = creditsView(null, {
    plan: activePlan(until, { free: true }),
    summary: creditSummary({
      plan: { kind: "complimentary", until, files_at: null },
    }),
  });
  const { target, click } = render(Sidebar, {
    account,
    current: null,
    page: "chat",
    onnavigate: () => {},
  });
  const links = target.querySelectorAll('a[href="/credits"]');
  expect(Array.from(links, (link) => link.textContent?.trim())).toEqual([
    "Credits",
  ]);
  expect(target.textContent).not.toContain("credits left");
  expect(target.textContent).not.toContain("free plan ends");
  click("Credits");
  expect(router.path).toBe("/credits");
});
