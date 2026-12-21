/** What each routine's switch and state line say. */

import type {
  CreditsView,
  HomeView,
  MissedView,
  RoutineView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { dayAndTime, when } from "../lib/format";

/** The word beside a routine's switch. */
export function switchLabel(routine: RoutineView): string {
  return routine.enabled ? "On" : "Off";
}

/**
 * Whether the page says that approvals stop a routine: they are "Ask me
 * first", and a routine that's on and still to run waits for them. One that
 * ran once says on its own line if its run waits.
 */
export function asksFirst(
  settings: SettingsView | null,
  routines: readonly RoutineView[],
): boolean {
  return (
    settings?.mode === "ask" &&
    routines.some((r) => r.enabled && !r.done && !r.auto)
  );
}

/** What a routine's state line says. */
export type RoutineState =
  /** It was asked to run now, and its home hasn't run it yet. */
  | { kind: "running" }
  /** It waits for a device to start the cloud home. */
  | { kind: "waits" }
  /** It waits for its home's new computer, the one before deleted. */
  | { kind: "new_computer" }
  /** A change to it hasn't reached its home yet. */
  | { kind: "pending" }
  /** A change to it waits for its cloud home to wake. */
  | { kind: "until_wake" }
  /** A change to it waits for its machine home to come online. */
  | { kind: "until_online" }
  /**
   * Its run waits for the user to answer an approval, since `since`, in the
   * chat `chat`.
   */
  | { kind: "waiting"; since: number; chat: string }
  /** It was to run once, and its time passed without it. */
  | { kind: "missed"; missed: MissedView }
  /** It was to run once, and ran at `at`. */
  | { kind: "done"; at: number }
  | { kind: "ran"; at: number }
  | { kind: "never" };

/** The states of a home that a change to a routine can't reach. */
const STOPPED: HomeView["state"]["kind"][] = [
  "asleep",
  "no_computer",
  "offline",
  "failed",
];

/**
 * `routine`'s state on `home`: a home whose computer was deleted waits for
 * its new one. A change waits for a stopped home to wake or come online.
 */
export function routineState(
  routine: RoutineView,
  home?: HomeView,
): RoutineState {
  if (routine.running) return { kind: "running" };
  if (routine.waits_for_device) {
    const deleted = home?.state.kind === "no_computer";
    return { kind: deleted ? "new_computer" : "waits" };
  }
  if (routine.pending) {
    if (!home || !STOPPED.includes(home.state.kind)) return { kind: "pending" };
    return { kind: home.kind === "cloud" ? "until_wake" : "until_online" };
  }
  if (routine.waiting) {
    const { since, chat } = routine.waiting;
    return { kind: "waiting", since, chat };
  }
  if (routine.missed) return { kind: "missed", missed: routine.missed };
  if (routine.last_run) {
    const kind = routine.done ? "done" : "ran";
    return { kind, at: routine.last_run };
  }
  return { kind: "never" };
}

/**
 * On the free tier, what a routine that's on says of its next run on Cloud,
 * in place of its state's line while it is still to run and nothing else
 * stands: that it waits for Cloud to be awake.
 */
export function freeWaitLine(
  routine: RoutineView,
  state: RoutineState,
  home: HomeView | undefined,
  credits: CreditsView | null,
): string | null {
  const free = credits?.free;
  if (!free || home?.kind !== "cloud" || !routine.enabled) return null;
  const toRun = state.kind === "never" || state.kind === "ran";
  return toRun ? free.routine_wait : null;
}

/** A state's line, in words, for a routine on the home `homeName`. */
export function stateLine(
  state: RoutineState,
  homeName: string,
  now = Date.now(),
): string {
  switch (state.kind) {
    case "running":
      return "Running…";
    case "waits":
      return (
        "Cloud can't start on its own yet, so the routine waits for one of " +
        "your devices."
      );
    case "new_computer":
      return `Waiting for ${homeName}'s new computer`;
    case "pending":
      return `Waiting for ${homeName}`;
    case "until_wake":
      return `Saved. ${homeName} picks up the change when it next wakes.`;
    case "until_online":
      return `Saved. ${homeName} picks up the change when it is next online.`;
    case "waiting":
      return `Waiting for you since ${when(state.since, now)}`;
    case "missed":
      return `Missed ${when(state.missed.at, now)}. The routine won't run.`;
    case "done":
      return `Ran ${dayAndTime(state.at, { now })}`;
    case "ran":
      return `Last ran ${when(state.at, now)}`;
    case "never":
      return "Hasn't run yet";
  }
}
