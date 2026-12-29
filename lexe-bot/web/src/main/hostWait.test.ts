// @vitest-environment happy-dom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type {
  AccountView,
  ChatView,
  HomeState,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import ChatPage from "../chat/ChatPage.svelte";
import { NO_BLOCKS } from "../lib/blocks";
import { views } from "../lib/views.svelte";
import { creditsView } from "../test/credits";
import { sizeMessageList } from "../test/list";
import Sidebar from "./Sidebar.svelte";

const NOTE = "Starting a new host. This can take about a minute.";
const BOOTING: HomeState = { kind: "waking", step: "booting" };

const account = {
  number: "1234 567 894",
  email: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as unknown as AccountView;

const home = (id: string, state: HomeState): HomeView => ({
  id,
  name: id === "h" ? "Cloud" : "Spare",
  kind: "cloud",
  state,
  selected: id === "h",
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

/** A turn of the open chat, waiting for home `h`. */
const queued: ChatView = {
  id: "c",
  home: "h",
  title: "Notes",
  model: null,
  run: "queued",
  model_quiet: false,
  cost: null,
  waiting_since: null,
  pending: false,
  held: true,
  browser: false,
  bot: null,
  level: null,
};

/** The client's homes: `h` in `state`, and any `others`. */
function setHomes(state: HomeState, others: HomeView[] = []) {
  views.homes = [home("h", state), ...others];
  flushSync();
}

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

let shown: Record<string, unknown>[] = [];

/** The sidebar and the open chat's page. */
function show() {
  views.credits = creditsView(null);
  views.chat = queued;
  views.blocks = { chat: queued.id, items: [] };
  const sidebar = document.body.appendChild(document.createElement("div"));
  const page = document.body.appendChild(document.createElement("div"));
  const props = {
    account,
    current: queued.id,
    page: "chat",
    onnavigate: () => {},
  } as const;
  shown.push(
    mount(Sidebar, { target: sidebar, props }),
    mount(ChatPage, { target: page, props: { routed: queued.id } }),
  );
  flushSync();
  const row = (id: string) =>
    [...sidebar.querySelectorAll(".home")].find((e) =>
      e.textContent?.includes(id === "h" ? "Cloud" : "Spare"),
    );
  return {
    /** The home's line under its name. */
    detail: (id = "h") => words(row(id)?.querySelector(".home-detail")),
    /** How far the home's bar says its wake is, or "unknown". */
    bar: (id = "h") => {
      const bar = row(id)?.querySelector("[role=progressbar]");
      return bar ? (bar.getAttribute("aria-valuenow") ?? "unknown") : null;
    },
    status: () => words(page.querySelector(".run")),
  };
}

sizeMessageList();

afterEach(() => {
  for (const component of shown) unmount(component);
  shown = [];
  document.body.replaceChildren();
  views.homes = [];
  views.chat = null;
  views.blocks = NO_BLOCKS;
});

describe("a wake that waits for a new host", () => {
  it("says so in its first step's place, with a bar that doesn't count", () => {
    const { detail, bar, status } = show();
    // The chat's status then says how long a wake takes, and to stay.
    const stay = "Keep lexe.bot open until Cloud starts.";
    const usual = `Waking Cloud usually takes under a minute. ${stay}`;
    setHomes({ kind: "waking", step: "placing" });
    expect(detail()).toBe("Finding a host (1 of 4)");
    expect(bar()).toBe("0.2");
    expect(status()).toBe(`Waking Cloud… Finding a host (1 of 4) ${usual}`);

    setHomes(BOOTING);
    expect(detail()).toBe(NOTE);
    expect(bar()).toBe("unknown");
    expect(status()).toBe(`Waking Cloud… ${NOTE} ${stay}`);

    setHomes({ kind: "waking", step: "verifying" });
    expect(detail()).toBe("Verifying the host (2 of 4)");
    expect(bar()).toBe("0.4");
    expect(status()).toBe(`Waking Cloud… Verifying the host (2 of 4) ${usual}`);
  });

  it("is that home's alone", () => {
    const { detail, bar } = show();
    const spare = (state: HomeState) => home("s", state);
    setHomes(BOOTING, [spare({ kind: "asleep" })]);
    expect(detail()).toBe(NOTE);
    expect(detail("s")).toBe("Wakes when you write");
    expect(bar("s")).toBeNull();

    const online = { kind: "online", computer: "ready" } as const;
    setHomes(BOOTING, [spare(online)]);
    expect(detail()).toBe(NOTE);
    expect(detail("s")).toBeUndefined();
    expect(bar("s")).toBeNull();
  });
});
