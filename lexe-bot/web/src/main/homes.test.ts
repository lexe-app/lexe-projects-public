import { describe, expect, it } from "vitest";
import type {
  DeletionState,
  HomeView,
  WakeStep,
  WhyOut,
} from "../../wasm/lexe_bot_wasm.js";
import { creditsView } from "../test/credits";
import {
  cantReach,
  computerDeleted,
  confirmsName,
  headLine,
  homeAsks,
  homeStatus,
  newChatLead,
  newComputer,
  noWake,
  removing,
  sidebarStatus,
  tryingAgain,
  waitedFor,
  wakeNote,
} from "./homes";

function home(kind: HomeView["kind"], state: HomeView["state"]): HomeView {
  return {
    id: "h",
    name: "Home",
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

describe("wakeNote", () => {
  it("says how long a wake takes, and to stay, while the home wakes", () => {
    const at = (step: WakeStep) =>
      wakeNote(home("cloud", { kind: "waking", step }));
    expect(at("placing")).toBe(
      "Waking Home usually takes under a minute. " +
        "Keep lexe.bot open until Home starts.",
    );
    // A new host's step says how long it takes.
    expect(at("booting")).toBe("Keep lexe.bot open until Home starts.");
    expect(wakeNote(home("cloud", { kind: "asleep" }))).toBeNull();
  });
});

describe("newChatLead", () => {
  it("says only the person reads a new chat unless its home's way is open", () => {
    const cloud = (level: HomeView["level"]) => ({
      ...home("cloud", { kind: "asleep" }),
      level,
    });
    const own = "Ask about anything. Only you can read your chats and files.";
    expect(newChatLead(cloud("tee"))).toBe(own);
    expect(newChatLead(cloud(null))).toBe(own);
    expect(newChatLead(undefined)).toBe(own);
    expect(newChatLead(cloud("unchecked"))).toBe("Ask about anything.");
    expect(newChatLead(cloud("zdr"))).toBe("Ask about anything.");
  });
});

describe("homeStatus", () => {
  it("wakes an asleep cloud home, and retries one that failed", () => {
    const wake = (label: string) => ({ kind: "wake", label });
    const asleep = home("cloud", { kind: "asleep" });
    const read = creditsView(null);
    expect(homeStatus(asleep, read).action).toEqual(wake("Wake now"));
    const error = { kind: "other", message: "Took too long" } as const;
    const failed = { kind: "failed", error } as const;
    expect(homeStatus(home("cloud", failed), read).action).toEqual(
      wake("Try again"),
    );
    expect(homeStatus(home("machine", failed), read).action).toBeUndefined();
    const online = { kind: "online", computer: "ready" } as const;
    expect(homeStatus(home("cloud", online), read).action).toBeUndefined();
  });

  it("sends a home refused for want of credit to the credit page", () => {
    const message = "lexe.bot needs a plan to run. Start the plan to go on.";
    const error = { kind: "no_credit", message } as const;
    const failed = home("cloud", { kind: "failed", error });
    const credits = { kind: "credits" };
    // In the core's words, by the credit line's, once the credit is read.
    expect(homeStatus(failed, null)).toEqual({
      label: "Out of credit",
      tone: "bad",
      detail: message,
      action: credits,
    });
    expect(homeStatus(failed, creditsView("no_plan"))).toEqual({
      label: "No plan",
      tone: "bad",
      detail: message,
      action: credits,
    });
  });

  it("offers no wake the credit would refuse, and says why", () => {
    const asleep = home("cloud", { kind: "asleep" });
    const status = (why: WhyOut | null) => homeStatus(asleep, creditsView(why));
    const out = (label: string) => ({
      label,
      tone: "bad",
      action: { kind: "credits" },
    });
    // In the credit line's words, whatever the reason.
    expect(status("no_plan")).toEqual(out("No plan"));
    expect(status("broken")).toEqual(out("No plan"));
    expect(status("lapsed")).toEqual(out("Plan lapsed"));
    expect(status("used_up")).toEqual(out("Out of credits"));
    expect(status("below_zero")).toEqual(out("Credit below zero"));
    expect(status("unknown")).toEqual(out("Out of credit"));
    // Until the credit is read, it is asleep, and no wake is offered.
    expect(homeStatus(asleep, null)).toEqual({
      label: "Asleep",
      tone: "plain",
      detail: null,
      action: undefined,
    });
    // Writing wakes it once the credit is read and allows it.
    expect(status(null)).toMatchObject({
      label: "Asleep",
      detail: "Wakes when you write",
      action: { kind: "wake", label: "Wake now" },
    });
    // A home that isn't asleep shows its own state.
    const waking = home("cloud", { kind: "waking", step: "placing" });
    expect(homeStatus(waking, creditsView("used_up")).label).toBe("Waking");
    const machine = home("machine", { kind: "offline" });
    expect(homeStatus(machine, creditsView("no_plan")).label).toBe("Offline");
  });

  it("names the computer while it starts or failed to", () => {
    const status = (computer: "ready" | "starting" | "failed") => {
      const { label, tone } = homeStatus(
        home("cloud", { kind: "online", computer }),
        creditsView(null),
      );
      return [label, tone];
    };
    expect(status("ready")).toEqual(["Online", "plain"]);
    expect(status("starting")).toEqual(["Starting", ""]);
    expect(status("failed")).toEqual(["Computer failed", "bad"]);
  });

  it("leads a retry or a new computer the credit would refuse to it", () => {
    const error = { kind: "other", message: "Took too long" } as const;
    const failed = home("cloud", { kind: "failed", error });
    const next = "when_used";
    const deleted = home("cloud", { kind: "no_computer", deleted_at: 0, next });
    const outs: WhyOut[] = ["used_up", "below_zero", "no_plan", "lapsed"];
    for (const [state, label] of [
      [failed, "Try again"],
      [deleted, "Start now"],
    ] as const) {
      const action = (why: WhyOut | null) =>
        homeStatus(state, creditsView(why)).action;
      // None until the credit is read, as credit may refuse it.
      expect(homeStatus(state, null).action).toBeUndefined();
      // The credit in the wake's place while out of it, for any reason.
      for (const why of outs) {
        expect(action(why), `${label}, ${why}`).toEqual({ kind: "credits" });
      }
      expect(action(null)).toEqual({ kind: "wake", label });
    }
  });
});

describe("sidebarStatus", () => {
  it("reads a home out of credit as asleep, as the credits line says why", () => {
    const credits = { kind: "credits" } as const;
    const asleep = home("cloud", { kind: "asleep" });
    const plain = { label: "Asleep", tone: "plain", action: credits };
    expect(sidebarStatus(asleep, creditsView("below_zero"))).toEqual(plain);
    const message = "Your allowance is used up.";
    const error = { kind: "no_credit", message } as const;
    const refused = home("cloud", { kind: "failed", error });
    expect(sidebarStatus(refused, creditsView("used_up"))).toEqual(plain);
    // Elsewhere, as homeStatus says.
    expect(sidebarStatus(asleep, creditsView(null))).toEqual(
      homeStatus(asleep, creditsView(null)),
    );
    const other = { kind: "other", message: "Took too long" } as const;
    const failed = home("cloud", { kind: "failed", error: other });
    expect(sidebarStatus(failed, creditsView("used_up")).tone).toBe("bad");
  });
});

describe("homeAsks", () => {
  const online = { kind: "online", computer: "ready" } as const;

  it("marks only a home that asks something of the person", () => {
    const read = creditsView(null);
    expect(homeAsks(home("cloud", online), read)).toBeNull();
    expect(homeAsks(home("cloud", { kind: "asleep" }), read)).toBeNull();
    const error = { kind: "network", message: "The session broke." } as const;
    const away = home("cloud", { kind: "unreachable", error });
    expect(homeAsks(away, read)).toBeNull();

    const pairing = { kind: "needs_code", error: null } as const;
    const unpaired = home("machine", { kind: "unpaired", pairing });
    expect(homeAsks(unpaired, read)).toEqual(
      expect.objectContaining({ label: "Not paired", tone: "" }),
    );
    // Want of credit is the credits line's to say.
    const asleep = home("cloud", { kind: "asleep" });
    expect(homeAsks(asleep, creditsView("used_up"))).toBeNull();
    const message = "Your allowance is used up.";
    const refusal = { kind: "no_credit", message } as const;
    const refused = home("cloud", { kind: "failed", error: refusal });
    expect(homeAsks(refused, creditsView("used_up"))).toBeNull();
    const next = "with_plan";
    const deleted = home("cloud", { kind: "no_computer", deleted_at: 0, next });
    expect(homeAsks(deleted, creditsView("no_plan"))).toEqual(
      expect.objectContaining({ label: "No computer" }),
    );
  });

  it("marks a full disk, then an update, in a home that works", () => {
    const warning = { title: "Disk almost full", body: "Free some space." };
    const disk = {
      label: "Disk",
      usage: "38 GB of 40 GB used",
      used: "38 GB",
      total: "40 GB",
      used_bytes: 38e9,
      total_bytes: 40e9,
      fraction: 0.95,
      warning,
    };
    const update = { release: "0.1.1-8f3c2a91d5e7", restarting: false };
    const full = { ...home("cloud", online), disk, update };
    expect(homeAsks(full, null)).toEqual({
      label: "Disk almost full",
      tone: "warn",
    });
    const updated = { ...home("machine", online), update };
    expect(homeAsks(updated, null)).toEqual({
      label: "Update ready",
      tone: "",
    });
  });
});

describe("a halted home", () => {
  const halt = {
    title: "This home has stopped",
    body: "The log is shorter. It runs nothing until it is started over.",
    action: "Start over",
    confirm: "Start this home over?",
  };

  it("says so in its halt's words, as a failed home's tone, with no wake", () => {
    const halted = home("cloud", { kind: "halted", halt });
    expect(homeStatus(halted, creditsView(null))).toEqual({
      label: "This home has stopped",
      tone: "bad",
    });
  });
});

describe("a home no wake can help", () => {
  const credits = { kind: "credits" } as const;
  const deleted = (next: "with_plan" | "when_used") =>
    home("cloud", { kind: "no_computer", deleted_at: 0, next });

  it("says why as its row does, with the credit page as the way out", () => {
    const asleep = home("cloud", { kind: "asleep" });
    expect(noWake(asleep, creditsView("below_zero"))).toEqual({
      label: "Credit below zero",
      tone: "bad",
      action: credits,
    });
    const message = "Your allowance is used up.";
    const error = { kind: "no_credit", message } as const;
    const refused = home("cloud", { kind: "failed", error });
    expect(noWake(refused, creditsView("used_up"))).toEqual({
      label: "Out of credits",
      tone: "bad",
      detail: message,
      action: credits,
    });
    expect(noWake(deleted("with_plan"), creditsView("broken"))).toEqual({
      label: "No computer",
      tone: "",
      detail: "Gets a new computer with the plan",
      action: credits,
    });
  });

  it("offers no wake, as one that makes a computer", () => {
    const when = deleted("when_used");
    expect(homeStatus(when, creditsView(null)).action).toEqual({
      kind: "wake",
      label: "Start now",
    });
    expect(noWake(when, creditsView(null))).toEqual({
      label: "No computer",
      tone: "",
      detail: "Gets a new computer when you write",
    });
  });
});

describe("a home the client can't reach", () => {
  const message = "An account may have at most 32 sockets open at a time";
  const error = { kind: "rate_limited", message } as const;
  const away = home("cloud", { kind: "unreachable", error });
  const WORDS =
    "An account may have at most 32 sockets open at a time. Trying again.";

  it("says so beside its name, with why, and offers no wake", () => {
    expect(homeStatus(away, creditsView(null))).toEqual({
      label: "Can't reach",
      tone: "bad",
      detail: WORDS,
    });
    expect(headLine(away, null)).toBe(`Cloud's computer · ${WORDS}`);
  });

  it("says so by its name where a sentence has room", () => {
    expect(cantReach(away)).toEqual({
      label: "Can't reach Home",
      detail: WORDS,
    });
    const failed = home("cloud", { kind: "failed", error });
    expect(cantReach(failed)).toBeNull();
  });

  it("doesn't double the words' full stop", () => {
    const broke = { kind: "network", message: "The session broke." } as const;
    expect(tryingAgain(broke)).toBe("The session broke. Trying again.");
  });
});

describe("removing a home", () => {
  const laptop = (state: DeletionState | null): HomeView => ({
    ...home("machine", { kind: "offline" }),
    name: "Work laptop",
    deletion: { warning: "Its chats go.", state },
  });

  it("says Removing while the core retires it, and while it goes", () => {
    for (const kind of ["asked", "working"] as const) {
      expect(removing(laptop({ kind }))).toBe(true);
      expect(homeStatus(laptop({ kind }), null).label).toBe("Removing");
    }
    const error = { kind: "other", message: "Couldn't" } as const;
    expect(removing(laptop({ kind: "failed", error }))).toBe(false);
    expect(removing(laptop(null))).toBe(false);
    expect(homeStatus(laptop(null), null).label).toBe("Offline");
  });

  it("takes the home's name, as the core does", () => {
    expect(confirmsName("Work laptop", laptop(null))).toBe(true);
    expect(confirmsName(" Work laptop ", laptop(null))).toBe(true);
    expect(confirmsName("work laptop", laptop(null))).toBe(false);
    expect(confirmsName("", laptop(null))).toBe(false);
  });
});

describe("a cloud home whose computer was deleted", () => {
  const now = Date.UTC(2026, 10, 14, 12);
  const deleted_at = Date.UTC(2026, 10, 4, 12) / 1000;
  const noComputer = (next: "with_plan" | "when_used") =>
    home("cloud", { kind: "no_computer", deleted_at, next });

  it("gets a new computer with the plan, by way of the credit page", () => {
    expect(homeStatus(noComputer("with_plan"), null)).toEqual({
      label: "No computer",
      tone: "",
      detail: "Gets a new computer with the plan",
      action: { kind: "credits" },
    });
    expect(computerDeleted(noComputer("with_plan"), now)).toBe(
      "Home's computer was deleted on Nov 4. A new computer comes with the " +
        "plan. Your chats are kept, but the deleted computer's files are " +
        "not.",
    );
  });

  it("gets a new computer when used, which Start now does", () => {
    expect(homeStatus(noComputer("when_used"), creditsView(null))).toEqual({
      label: "No computer",
      tone: "",
      detail: "Gets a new computer when you write",
      action: { kind: "wake", label: "Start now" },
    });
    expect(computerDeleted(noComputer("when_used"), now)).toBe(
      "Home's computer was deleted on Nov 4. A new computer starts when " +
        "you next use Home. Your chats are kept, but the deleted " +
        "computer's files are not.",
    );
  });

  it("leaves its Settings head line to the sentence under it", () => {
    expect(headLine(noComputer("when_used"), null)).toBe("Cloud's computer");
    const asleep = home("cloud", { kind: "asleep" });
    expect(headLine(asleep, creditsView(null))).toBe(
      "Cloud's computer · Wakes when you write",
    );
    const online = { kind: "online", computer: "ready" } as const;
    expect(headLine(home("machine", online), null)).toBe("Your computer");
  });

  it("is waited for as its new computer", () => {
    const cloud = { ...noComputer("with_plan"), name: "Cloud" };
    expect(waitedFor(cloud)).toBe("Cloud's new computer");
    expect(waitedFor({ ...cloud, state: { kind: "asleep" } })).toBe("Cloud");
  });

  it("says a new computer's files from before are gone", () => {
    const asleep = home("cloud", { kind: "asleep" });
    expect(newComputer({ ...asleep, files_gone_before: deleted_at }, now)).toBe(
      "Home has a new computer, so files from before Nov 4 are gone.",
    );
    expect(newComputer(asleep, now)).toBeNull();
    expect(computerDeleted(asleep, now)).toBeNull();
  });
});
