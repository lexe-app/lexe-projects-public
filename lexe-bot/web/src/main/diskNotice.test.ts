// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type {
  AccountView,
  DiskView,
  HomeState,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import Sidebar from "./Sidebar.svelte";

const account = {
  number: "1234 567 894",
  email: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as unknown as AccountView;

const FULL: DiskView = {
  label: "Disk",
  usage: "37 GB of 40 GB used",
  used: "37 GB",
  total: "40 GB",
  used_bytes: 37 * 2 ** 30,
  total_bytes: 40 * 2 ** 30,
  fraction: 0.925,
  warning: { title: "Almost full", body: "Delete what you don't need." },
};

const cloud = (state: HomeState, disk: DiskView | null): HomeView => ({
  id: "h",
  name: "Cloud",
  kind: "cloud",
  state,
  selected: true,
  disk,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connectors: [],
  connect: { can: null, flow: null, listed: null },
  new_chat: { kind: "plain", suggestions: [] },
  files: {
    folder: null,
    file: null,
    changes_files: false,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
  level: null,
  enclave: null,
});

/** The sidebar with only `home`; what shows under it. */
function under(home: HomeView) {
  views.homes = [home];
  views.credits = creditsView(null);
  const { target } = render(Sidebar, {
    account,
    current: null,
    page: "chat",
    onnavigate: () => {},
  });
  return [...target.querySelectorAll(".home .under")].map((e) =>
    e.textContent?.replace(/\s+/g, " ").trim(),
  );
}

describe("a full disk's warning, under its home", () => {
  it("stays while the home sleeps, beside its wake", () => {
    expect(under(cloud({ kind: "asleep" }, FULL))).toEqual([
      "Wake now Desktop",
      "Almost full",
    ]);
  });

  it("gives way to a halted home's notice", () => {
    const halt = {
      title: "This home has stopped",
      body: "It runs nothing until it is started over.",
      action: "Start over",
      confirm: "Start this home over?",
    };
    expect(under(cloud({ kind: "halted", halt }, FULL))).toEqual([
      "Desktop",
      `${halt.body} ${halt.action}`,
    ]);
  });

  it("goes with the warning", () => {
    const online = { kind: "online", computer: "ready" } as const;
    expect(under(cloud(online, { ...FULL, warning: null }))).toEqual([
      "Desktop",
    ]);
    expect(under(cloud(online, null))).toEqual(["Desktop"]);
  });
});
