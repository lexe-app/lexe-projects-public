import { describe, expect, it } from "vitest";
import type {
  HomeView,
  RoutineView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { creditsView, freeView } from "../test/credits";
import { verificationView } from "../test/verification";
import {
  asksFirst,
  freeWaitLine,
  routineState,
  stateLine,
  switchLabel,
} from "./state";

function routine(change: Partial<RoutineView> = {}): RoutineView {
  return {
    id: "r",
    home: "h",
    schedule: { kind: "cron", expr: "0 9 * * *", tz: "UTC" },
    prompt: "Water the plants",
    name: null,
    posts: { kind: "fresh" },
    chat_deleted: false,
    chat: null,
    enabled: true,
    done: false,
    auto: false,
    pending: false,
    running: false,
    last_run: null,
    waiting: null,
    missed: null,
    waits_for_device: false,
    ...change,
  };
}

/** The home "h", of `kind`, in `state`. */
function home(kind: HomeView["kind"], state: HomeView["state"]): HomeView {
  return {
    id: "h",
    name: kind === "cloud" ? "Cloud" : "Work laptop",
    kind,
    state,
    selected: false,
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

const cloud = (state: HomeView["state"]) => home("cloud", state);
const machine = (state: HomeView["state"]) => home("machine", state);

const ask: SettingsView = {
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
  deposit: { kind: "checking" },
  earlier_deposits: [],
  verification: verificationView(),
  version: "lexe.bot 0.1.2",
};

describe("switchLabel", () => {
  it("says whether it is on", () => {
    expect(switchLabel(routine())).toBe("On");
    expect(switchLabel(routine({ enabled: false }))).toBe("Off");
  });
});

describe("routineState", () => {
  it("waits for a device before a change waits for its home", () => {
    const waits = routine({ waits_for_device: true, pending: true });
    expect(routineState(waits)).toEqual({ kind: "waits" });
  });

  it("waits for its home's new computer, the one before deleted", () => {
    const deleted = cloud({
      kind: "no_computer",
      deleted_at: 1_700_000_000,
      next: "with_plan",
    });
    const waits = routine({ waits_for_device: true });
    expect(routineState(waits, deleted)).toEqual({ kind: "new_computer" });
    expect(stateLine({ kind: "new_computer" }, "Cloud")).toBe(
      "Waiting for Cloud's new computer",
    );
    const asleep = cloud({ kind: "asleep" });
    expect(routineState(waits, asleep)).toEqual({ kind: "waits" });
  });

  it("says what a change waits for, by its home's state", () => {
    const pending = routine({ pending: true });
    const error = { kind: "network", message: "Can't reach it" } as const;
    const cases: [HomeView | undefined, string][] = [
      [cloud({ kind: "asleep" }), "until_wake"],
      [cloud({ kind: "failed", error }), "until_wake"],
      [machine({ kind: "offline" }), "until_online"],
      [machine({ kind: "failed", error }), "until_online"],
      [cloud({ kind: "waking", step: "starting" }), "pending"],
      [machine({ kind: "connecting" }), "pending"],
      [undefined, "pending"],
    ];
    for (const [home, kind] of cases) {
      expect(routineState(pending, home), home?.state.kind).toEqual({ kind });
    }
    const deleted = cloud({
      kind: "no_computer",
      deleted_at: 1_700_000_000,
      next: "with_plan",
    });
    expect(routineState(pending, deleted)).toEqual({
      kind: "until_wake",
    });

    expect(stateLine({ kind: "until_wake" }, "Cloud")).toBe(
      "Saved. Cloud picks up the change when it next wakes.",
    );
    expect(stateLine({ kind: "until_online" }, "Work laptop")).toBe(
      "Saved. Work laptop picks up the change when it is next online.",
    );
  });

  it("says when it last ran, or that it hasn't", () => {
    const ran = routine({ last_run: 1_700_000_000_000 });
    expect(routineState(ran)).toEqual({ kind: "ran", at: ran.last_run });
    expect(routineState(routine())).toEqual({ kind: "never" });
  });
});

describe("a routine's line, in order", () => {
  // Nov 14, noon UTC, and an hour before.
  const now = Date.UTC(2026, 10, 14, 12);
  const before = now - 60 * 60 * 1000;
  const line = (r: RoutineView) => stateLine(routineState(r), "Cloud", now);

  it("says a change waits for its home, first", () => {
    const waiting = { chat: "c", since: before };
    const pending = routine({ pending: true, waiting });
    expect(line(pending)).toBe("Waiting for Cloud");
  });

  it("says its run waits for you, before when it last ran", () => {
    const waiting = routine({
      waiting: { chat: "c", since: before },
      last_run: before,
    });
    // In the chat it waits in, which the line links to.
    expect(routineState(waiting)).toEqual({
      kind: "waiting",
      since: before,
      chat: "c",
    });
    expect(line(waiting)).toMatch(
      /^Waiting for you since (\w{3} \d{1,2}, )?\d{1,2}:\d\d [AP]M$/,
    );
  });

  it("says a run it missed won't run", () => {
    const never = routine({ missed: { kind: "wont_run", at: before } });
    expect(line(never)).toMatch(/^Missed .+\. The routine won't run\.$/);
  });

  it("says when it last ran, or that it hasn't", () => {
    expect(line(routine({ last_run: before }))).toMatch(/^Last ran /);
    expect(line(routine())).toBe("Hasn't run yet");
  });

  it("says when one that ran once ran, with its day even today", () => {
    const done = routine({ done: true, last_run: before });
    expect(routineState(done)).toEqual({ kind: "done", at: before });
    expect(line(done)).toMatch(/^Ran \w{3} \d{1,2}, \d{1,2}:\d\d\s[AP]M$/);
  });
});

describe("asksFirst", () => {
  const goesAhead = routine({ auto: true });

  it("says Ask me first stops a routine that waits for it", () => {
    expect(asksFirst(ask, [goesAhead, routine()])).toBe(true);
    expect(asksFirst(null, [routine()])).toBe(false);
  });

  it("says nothing while every routine that's on goes ahead", () => {
    const off = routine({ enabled: false });
    expect(asksFirst(ask, [goesAhead, off])).toBe(false);
    expect(asksFirst(ask, [])).toBe(false);
  });

  it("says nothing while approvals go ahead", () => {
    const auto = { ...ask, mode: "auto" } as const;
    expect(asksFirst(auto, [routine()])).toBe(false);
  });

  it("says nothing of a routine that ran once, unless one is to run", () => {
    const done = routine({ done: true, last_run: 1 });
    expect(asksFirst(ask, [done])).toBe(false);
    expect(asksFirst(ask, [done, routine()])).toBe(true);
  });
});

describe("freeWaitLine", () => {
  const free = creditsView(null, { free: freeView });
  const asleep = cloud({ kind: "asleep" });

  it("says a routine on Cloud waits for it to be awake", () => {
    const never = routine();
    const ran = routine({ last_run: 1_700_000_000 });
    for (const r of [never, ran]) {
      const state = routineState(r, asleep);
      expect(freeWaitLine(r, state, asleep, free)).toBe("Waits for Cloud.");
    }
  });

  it("says nothing with a plan, off Cloud, off, or as it runs", () => {
    const on = routine();
    const state = routineState(on, asleep);
    expect(freeWaitLine(on, state, asleep, creditsView(null))).toBeNull();
    const laptop = machine({ kind: "asleep" });
    expect(freeWaitLine(on, state, laptop, free)).toBeNull();
    const off = routine({ enabled: false });
    expect(freeWaitLine(off, state, asleep, free)).toBeNull();
    const running = routine({ running: true });
    const runs = routineState(running, asleep);
    expect(freeWaitLine(running, runs, asleep, free)).toBeNull();
  });
});
