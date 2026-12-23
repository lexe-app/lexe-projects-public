import { describe, expect, it } from "vitest";
import type {
  CreditsView,
  DepositView,
  HomeView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { creditsView } from "../test/credits";
import { verificationView } from "../test/verification";
import { depositLines, depositWake } from "./deposit";

const now = Date.UTC(2026, 10, 14, 12);
// Dec 4, in unix seconds.
const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;

function settings(deposit: DepositView, earlier: number[] = []): SettingsView {
  return {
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
    deposit,
    earlier_deposits: earlier.map((expires_at) => ({ expires_at })),
    verification: verificationView(),
    version: "lexe.bot 0.1.2",
  };
}

const lines = (s: SettingsView) => depositLines(s, null, now);
const notKept = (
  reason: Extract<DepositView, { kind: "not_kept" }>["reason"],
) => ({ kind: "not_kept", reason }) as const;

describe("depositLines", () => {
  it("says what the copy lets lexe.cloud do", () => {
    const kept = { kind: "kept", expires_at: DEC_4 } as const;
    expect(lines(settings(kept))).toEqual([
      "lexe.cloud holds Cloud's key until Dec 4, and can start Cloud for a " +
        "routine while your devices are off.",
    ]);
    expect(lines(settings({ kind: "working" }))).toEqual([
      "Giving Cloud's key to lexe.cloud…",
    ]);
    // Without a cloud home, and until the first check knows whether it may
    // leave the copy.
    expect(lines(settings({ kind: "no_cloud_home" }))).toEqual([]);
    expect(lines(settings({ kind: "checking" }))).toEqual([]);
    expect(lines(settings(notKept({ kind: "never_opened" })))).toEqual([
      "Routines can't start Cloud until Cloud wakes once from this device. " +
        "To wake Cloud, send Cloud a message.",
    ]);
    const error = { kind: "network", message: "No key service" } as const;
    expect(lines(settings(notKept({ kind: "failed", error })))).toEqual([
      "Couldn't give Cloud's key to lexe.cloud. Reason: No key service",
    ]);
    expect(lines(settings(notKept({ kind: "waiting" })))).toEqual([
      "So that routines can start Cloud while your devices are off, this " +
        "device gives Cloud's key to lexe.cloud, the service that runs " +
        "Cloud, the next time this device reaches Cloud.",
    ]);
  });

  it("says each earlier copy", () => {
    const earlier =
      "An earlier copy of Cloud's key stays with lexe.cloud until Dec 4. " +
      "That copy can't be withdrawn.";
    const checking = settings({ kind: "checking" }, [DEC_4]);
    expect(lines(checking)).toEqual([earlier]);
    const kept = { kind: "kept", expires_at: DEC_4 } as const;
    const shown = lines(settings(kept, [DEC_4, DEC_4]));
    expect(shown).toHaveLength(3);
    expect(shown.slice(1)).toEqual([earlier, earlier]);
  });
});

describe("depositWake", () => {
  const never = settings(notKept({ kind: "never_opened" }));
  const cloud = (
    state: HomeView["state"],
    deletion: HomeView["deletion"] = null,
  ) => ({ id: "cloud", kind: "cloud", state, deletion }) as HomeView;
  const asleep = cloud({ kind: "asleep" });
  const read = creditsView(null);
  /** The label of the wake offered for `home`, and the line it asks by. */
  const offered = (home: HomeView, credits: CreditsView | null = read) => {
    const wake = depositWake(never, [home], credits);
    return { label: wake?.label, line: depositLines(never, wake, now)[0] };
  };
  const ask =
    "Routines can't start Cloud until Cloud wakes once from this device. To " +
    "wake Cloud, send Cloud a message";

  it("offers to wake the cloud home that needs to open from here", () => {
    const laptop = {
      id: "laptop",
      kind: "machine",
      state: { kind: "offline" },
    };
    const wake = depositWake(never, [laptop as HomeView, asleep], read);
    expect(wake).toEqual({ home: asleep, label: "Wake now" });
  });

  it("offers the wake the cloud home's row offers, by its label", () => {
    expect(offered(asleep)).toEqual({
      label: "Wake now",
      line: `${ask}, or press Wake now.`,
    });
    const error = { kind: "other", message: "No host" } as const;
    expect(offered(cloud({ kind: "failed", error }))).toEqual({
      label: "Try again",
      line: `${ask}, or press Try again.`,
    });
    const deleted = { kind: "no_computer", deleted_at: 0 } as const;
    expect(offered(cloud({ ...deleted, next: "when_used" }))).toEqual({
      label: "Start now",
      line: `${ask}, or press Start now.`,
    });
  });

  it("offers none while the row offers none, and asks for a message", () => {
    const none = { label: undefined, line: `${ask}.` };
    const deleted = { kind: "no_computer", deleted_at: 0 } as const;
    expect(offered(cloud({ ...deleted, next: "with_plan" }))).toEqual(none);
    expect(offered(asleep, creditsView("used_up"))).toEqual(none);
    expect(offered(asleep, null)).toEqual(none);
    const error = { kind: "other", message: "No host" } as const;
    for (const credits of [null, creditsView("used_up")]) {
      expect(offered(cloud({ kind: "failed", error }), credits)).toEqual(none);
      const whenUsed = { ...deleted, next: "when_used" } as const;
      expect(offered(cloud(whenUsed), credits)).toEqual(none);
    }
    expect(offered(cloud({ kind: "waking", step: "booting" }))).toEqual(none);
    const removal = { warning: "", state: { kind: "working" } } as const;
    expect(offered(cloud({ kind: "asleep" }, removal))).toEqual(none);
  });

  it("doesn't once the home needs no wake from here", () => {
    const waiting = settings(notKept({ kind: "waiting" }));
    expect(depositWake(waiting, [asleep], read)).toBeNull();
    expect(
      depositWake(settings({ kind: "working" }), [asleep], read),
    ).toBeNull();
  });
});
