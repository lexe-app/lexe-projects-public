// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  HomeState,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { openDesktopView } from "../desktop/open";
import { views } from "../lib/views.svelte";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import Sidebar from "./Sidebar.svelte";

vi.mock("../desktop/open", () => ({ openDesktopView: vi.fn() }));

const account = {
  number: "1234 567 894",
  email: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as unknown as AccountView;

const home = (
  name: string,
  kind: HomeView["kind"],
  state: HomeState,
): HomeView => ({
  id: name.toLowerCase(),
  name,
  kind,
  state,
  selected: kind === "cloud",
  disk: null,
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

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** The sidebar, no chat open, with a cloud home in `state` and a machine. */
function sidebar(state: HomeState) {
  views.homes = [
    home("Cloud", "cloud", state),
    home("Laptop", "machine", { kind: "online", computer: "ready" }),
  ];
  views.credits = creditsView(null);
  const { target } = render(Sidebar, {
    account,
    current: null,
    page: "other",
    onnavigate: () => {},
  });
  const row = (name: string) =>
    [...target.querySelectorAll(".home")].find(
      (li) => words(li.querySelector(".home-name")) === name,
    )!;
  const desktop = (name: string) =>
    [...row(name).querySelectorAll("button")].find(
      (b) => words(b) === "Desktop",
    );
  return { row, desktop };
}

describe("the sidebar's Desktop", () => {
  it("opens the cloud home's desktop, the button its opener", () => {
    const { desktop } = sidebar({ kind: "online", computer: "ready" });
    const button = desktop("Cloud")!;
    button.click();
    expect(openDesktopView).toHaveBeenCalledExactlyOnceWith("cloud", button);
  });

  it("follows a sleeping home's wake, on its line", () => {
    const { row, desktop } = sidebar({ kind: "asleep" });
    expect(words(desktop("Cloud")!.parentElement)).toBe("Wake now Desktop");
    expect(
      row("Cloud").querySelector(".home-row")!.contains(desktop("Cloud")!),
    ).toBe(false);
  });

  it("isn't on a machine home's row", () => {
    const { row, desktop } = sidebar({ kind: "asleep" });
    expect(row("Laptop")).toBeDefined();
    expect(desktop("Laptop")).toBeUndefined();
  });
});
