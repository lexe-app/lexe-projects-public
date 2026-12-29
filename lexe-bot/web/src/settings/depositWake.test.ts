// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import type {
  AccountView,
  Client,
  HomeView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import { verificationView } from "../test/verification";
import SettingsPage from "./SettingsPage.svelte";

const sent: { kind: string }[] = [];
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
} as unknown as Client);
afterEach(() => {
  sent.length = 0;
  views.settings = null;
  views.homes = [];
  views.credits = null;
});

const account = {
  number: "1234 567 894",
  email: null,
  email_refused: false,
  changing_password: false,
  deletion: null,
  email_change: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as AccountView;

/** The settings, with the key not left. */
const neverOpened: SettingsView = {
  model: null,
  model_fixed: false,
  new_chat_model: null,
  mode: "ask",
  send: {
    mode: "ask",
    label: "",
    detail: "",
    mail: "",
    confirm: { title: "", body: "", action: "" },
  },
  memory: true,
  about: {
    name: null,
    max_name_chars: 60,
    tz: null,
    name_changed: null,
    tz_changed: null,
  },
  deposit: { kind: "not_kept", reason: { kind: "never_opened" } },
  earlier_deposits: [],
  verification: verificationView(),
  version: "lexe.bot 0.1.2",
};

function cloud(state: HomeView["state"]): HomeView {
  return {
    id: "cloud",
    name: "Cloud",
    kind: "cloud",
    state,
    selected: true,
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
  };
}

/** Settings with the cloud home in `state`, and the deposit's lines. */
function settings(state: HomeView["state"]) {
  views.settings = neverOpened;
  views.homes = [cloud(state)];
  views.credits = creditsView(null);
  const page = render(SettingsPage, {
    section: "agent",
    account,
    ondelete: () => {},
  });
  const deposit = page.target.querySelector(".deposit")!;
  return { ...page, deposit };
}

describe("the line under While you're away", () => {
  it("offers the wake the cloud home needs to open from here", () => {
    const { deposit } = settings({ kind: "asleep" });
    expect(deposit.querySelector(".hint")?.textContent).toBe(
      "Routines can't start Cloud until Cloud wakes once from this device. " +
        "To wake Cloud, send Cloud a message, or press Wake now.",
    );
    const button = deposit.querySelector("button")!;
    expect(button.textContent?.trim()).toBe("Wake now");
    button.click();
    expect(sent).toEqual([{ kind: "wake", home: "cloud" }]);
    // The button goes as the home wakes, so focus goes to the block.
    expect(document.activeElement).toBe(deposit);
  });

  it("offers the wake the home's row offers, by its label", () => {
    const error = { kind: "other", message: "No host" } as const;
    const { deposit } = settings({ kind: "failed", error });
    expect(deposit.querySelector(".hint")?.textContent).toBe(
      "Routines can't start Cloud until Cloud wakes once from this device. " +
        "To wake Cloud, send Cloud a message, or press Try again.",
    );
    const button = deposit.querySelector("button")!;
    expect(button.textContent?.trim()).toBe("Try again");
    button.click();
    expect(sent).toEqual([{ kind: "wake", home: "cloud" }]);
  });

  it("offers none while the home wakes, and asks for a message", () => {
    const { deposit } = settings({ kind: "waking", step: "booting" });
    expect(deposit.querySelector(".hint")?.textContent).toBe(
      "Routines can't start Cloud until Cloud wakes once from this device. " +
        "To wake Cloud, send Cloud a message.",
    );
    expect(deposit.querySelector("button")).toBeNull();
  });
});
