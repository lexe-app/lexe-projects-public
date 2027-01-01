/** How a home's state reads. */

import type {
  CreditsView,
  ErrorView,
  HomeView,
  WakeStep,
} from "../../wasm/lexe_bot_wasm.js";
import { outLabel, standing } from "../credits/out";
import { day, sentence } from "../lib/format";
import type { IconName } from "../ui/icons";

/** The steps a person counts. A wake waiting for a new host is at the first. */
const WAKE_STEPS: WakeStep[] = [
  "placing",
  "verifying",
  "provisioning",
  "starting",
];

const WAKE_LABELS: Record<WakeStep, string> = {
  placing: "Finding a host",
  booting: "Starting a new host. This can take about a minute.",
  verifying: "Verifying the host",
  provisioning: "Handing it your keys",
  starting: "Starting the agent",
};

/** The icon of `home`'s kind: the cloud, or a computer of the user's. */
export function homeIcon(home: HomeView): IconName {
  return home.kind === "cloud" ? "cloud" : "laptop";
}

export interface HomeStatus {
  label: string;
  /**
   * The pill's colour: red where it went wrong, amber where something will
   * be lost unless the person acts, else grey. A home that works, or sleeps
   * until it is used, is the common case, so it is `plain`: words alone.
   */
  tone: "warn" | "bad" | "" | "plain";
  /** More on the state, such as a wake's step. */
  detail?: string | null;
  /** For a wake: how far, from 0 to 1, or null while that isn't known. */
  progress?: number | null;
  /** What the user can do about it: wake it, or see their credit. */
  action?: { kind: "wake"; label: string } | { kind: "credits" };
}

const CREDITS = { kind: "credits" } as const;

/** How `home` reads, with the account's `credits`, null until read. */
export function homeStatus(
  home: HomeView,
  credits: CreditsView | null,
): HomeStatus {
  if (removing(home)) return { label: "Removing", tone: "" };
  const state = home.state;
  switch (state.kind) {
    case "asleep":
      if (wakeRefused(home, credits)) {
        return { label: outLabel(credits), tone: "bad", action: CREDITS };
      }
      return {
        label: "Asleep",
        tone: "plain",
        // Writing wakes it only while the account can run, once known.
        detail: standing(credits) === "ready" ? "Wakes when you write" : null,
        action: wake(home, credits, "Wake now"),
      };
    // Its computer was deleted: a new one comes with the plan, or starts
    // when it is next used, which "Start now" does.
    case "no_computer":
      return state.next === "with_plan"
        ? {
            label: "No computer",
            tone: "",
            detail: "Gets a new computer with the plan",
            action: CREDITS,
          }
        : {
            label: "No computer",
            tone: "",
            detail: "Gets a new computer when you write",
            action: wake(home, credits, "Start now"),
          };
    case "waking": {
      const at = WAKE_STEPS.indexOf(state.step);
      return {
        label: "Waking",
        tone: "",
        detail: wakeLabel(home),
        // How long a new host takes to boot isn't known.
        progress:
          state.step === "booting" ? null : (at + 1) / (WAKE_STEPS.length + 1),
      };
    }
    case "offline":
      return {
        label: "Offline",
        tone: "",
        detail: `${home.name} isn't running lexe.bot`,
      };
    case "connecting":
      return { label: "Connecting", tone: "" };
    // The client tries again by itself, so there is nothing to do.
    case "unreachable":
      return {
        label: "Can't reach",
        tone: "bad",
        detail: tryingAgain(state.error),
      };
    case "unpaired":
      return {
        label: "Not paired",
        tone: "",
        detail:
          state.pairing.kind === "checking"
            ? "Checking the code…"
            : `Pair this device to use ${home.name} here`,
      };
    case "online":
      switch (state.computer) {
        case "starting":
          return {
            label: "Starting",
            tone: "",
            detail: `${home.name}'s computer is starting`,
          };
        case "failed":
          return {
            label: "Computer failed",
            tone: "bad",
            detail: `${home.name}'s computer failed to start`,
          };
        default:
          return { label: "Online", tone: "plain" };
      }
    // Its notice, under the home, says why and starts it over.
    case "halted":
      return { label: state.halt.title, tone: "bad" };
    case "failed":
      // Refused for want of credit, which only adding some mends.
      if (state.error.kind === "no_credit") {
        return {
          label: outLabel(credits),
          tone: "bad",
          detail: state.error.message,
          action: CREDITS,
        };
      }
      return {
        label: "Failed",
        tone: "bad",
        detail: state.error.message,
        // A cloud home's wake failed, and may take another.
        action:
          home.kind === "cloud" ? wake(home, credits, "Try again") : undefined,
      };
  }
}

/**
 * How `home` reads in the sidebar, whose credits line says when the account
 * is out of credit: as `homeStatus` says, but a cloud home that can't wake
 * for want of credit reads as asleep.
 */
export function sidebarStatus(
  home: HomeView,
  credits: CreditsView | null,
): HomeStatus {
  const status = homeStatus(home, credits);
  if (!refusedForCredit(home, credits)) return status;
  return { label: "Asleep", tone: "plain", action: status.action };
}

/**
 * What `home` asks of the person, as its pill, or null while it asks
 * nothing. In the phone's drawer, where each home has one line, only such a
 * home is marked. Want of credit is the drawer's credits line's to say.
 */
export function homeAsks(
  home: HomeView,
  credits: CreditsView | null,
): Pick<HomeStatus, "label" | "tone"> | null {
  if (removing(home)) return null;
  const status = homeStatus(home, credits);
  const state = home.state;
  const asks =
    status.action?.kind === "credits" ||
    state.kind === "halted" ||
    state.kind === "failed" ||
    (state.kind === "unpaired" && state.pairing.kind !== "checking") ||
    (state.kind === "online" && state.computer === "failed");
  if (asks && !refusedForCredit(home, credits)) return status;
  if (home.disk?.warning) {
    return { label: home.disk.warning.title, tone: "warn" };
  }
  if (home.update) return { label: "Update ready", tone: "" };
  return null;
}

/**
 * Why no wake can help `home`, as its row says it, for a desktop's view
 * that closed so. The view never makes a computer, so the row's way out
 * goes with it only if it is the credit page, not "Start now".
 */
export function noWake(
  home: HomeView,
  credits: CreditsView | null,
): HomeStatus {
  const status = homeStatus(home, credits);
  if (status.action?.kind !== "credits") status.action = undefined;
  return status;
}

/**
 * A wake of `home` by a button that says `label`. Credit may refuse it, so
 * none is offered until the credit is read, and while the account is out
 * of it, the credit page in its place.
 */
function wake(
  home: HomeView,
  credits: CreditsView | null,
  label: string,
): HomeStatus["action"] {
  if (wakeRefused(home, credits)) return CREDITS;
  return standing(credits) === "ready" ? { kind: "wake", label } : undefined;
}

/** Whether `home` sleeps, or failed to wake, for want of credit. */
function refusedForCredit(
  home: HomeView,
  credits: CreditsView | null,
): boolean {
  const state = home.state;
  return state.kind === "failed"
    ? state.error.kind === "no_credit"
    : state.kind === "asleep" && wakeRefused(home, credits);
}

/** Whether a wake of `home` would be refused for want of credit. */
export function wakeRefused(
  home: HomeView,
  credits: CreditsView | null,
): boolean {
  return home.kind === "cloud" && credits?.summary?.standing.kind === "out";
}

/**
 * Why a message waits on `home` for want of credit, in the core's words:
 * its wake was refused for it, or it is a cloud home asleep while the
 * account is out of credit, which only a wake asked for by name would try.
 */
export function waitsForCredit(
  home: HomeView,
  credits: CreditsView | null,
): { label: string; detail: string } | null {
  const state = home.state;
  if (state.kind === "failed" && state.error.kind === "no_credit") {
    return { label: outLabel(credits), detail: state.error.message };
  }
  const why = credits?.why_out_message;
  if (state.kind === "asleep" && home.kind === "cloud" && why) {
    return { label: outLabel(credits), detail: why };
  }
  return null;
}

/** A heading and words for `home` while the client can't reach it. */
export function cantReach(
  home: HomeView,
): { label: string; detail: string } | null {
  const state = home.state;
  if (state.kind !== "unreachable") return null;
  return {
    label: `Can't reach ${home.name}`,
    detail: tryingAgain(state.error),
  };
}

/** `error`'s words, then that the client tries again by itself. */
export function tryingAgain(error: ErrorView): string {
  return `${sentence(error.message)} Trying again.`;
}

/** Whether `home`'s pairing form shows: `asked` for, or under way. */
export function pairShown(home: HomeView, asked: boolean): boolean {
  const state = home.state;
  if (state.kind !== "unpaired") return false;
  const { pairing } = state;
  return asked || pairing.kind === "checking" || !!pairing.error;
}

/** Whether `home` is being removed: retiring it, or the server forgets it. */
export function removing(home: HomeView): boolean {
  const kind = home.deletion?.state?.kind;
  return kind === "asked" || kind === "working";
}

/** Whether `typed` confirms removing `home`: its name, as the core checks. */
export function confirmsName(typed: string, home: HomeView): boolean {
  return typed.trim() === home.name;
}

/** The wake's step, as a phrase, while the home wakes. */
export function wakeLabel(home: HomeView): string | null {
  if (home.state.kind !== "waking") return null;
  const step = home.state.step;
  if (step === "booting") return WAKE_LABELS.booting;
  const at = WAKE_STEPS.indexOf(step);
  return `${WAKE_LABELS[step]} (${at + 1} of ${WAKE_STEPS.length})`;
}

/**
 * While `home` wakes: about how long the wake takes, and that lexe.bot must
 * stay open, as this client checks the host and hands the home its key.
 */
export function wakeNote(home: HomeView): string | null {
  const state = home.state;
  if (state.kind !== "waking") return null;
  const stay = `Keep lexe.bot open until ${home.name} starts.`;
  // A new host's step says how long it takes.
  if (state.step === "booting") return stay;
  return `Waking ${home.name} usually takes under a minute. ${stay}`;
}

/**
 * A new chat's lead: that what is said and kept is private, unless the
 * home's level says otherwise, or on a home that is the user's own machine,
 * where lexe.bot works.
 */
export function newChatLead(home: HomeView | undefined): string {
  if (home?.kind === "machine") {
    return `lexe.bot works here in the folders that ${home.name} shares with it.`;
  }
  const level = home?.level;
  return level && level !== "tee"
    ? "Ask about anything."
    : "Ask about anything. Only you can read your chats and files.";
}

/**
 * For a cloud home whose computer was deleted: when, and what comes next,
 * in Settings and in place of the empty chat's lead.
 */
export function computerDeleted(
  home: HomeView,
  now = Date.now(),
): string | null {
  const state = home.state;
  if (state.kind !== "no_computer") return null;
  const next =
    state.next === "with_plan"
      ? "A new computer comes with the plan."
      : `A new computer starts when you next use ${home.name}.`;
  const on = day(state.deleted_at * 1000, { now });
  const deleted = `${home.name}'s computer was deleted on ${on}.`;
  return (
    `${deleted} ${next} Your chats are kept, but the deleted computer's ` +
    "files are not."
  );
}

/**
 * A home's head line in Settings: its kind, then its detail, unless its
 * computer was deleted, which the row's own sentence says in full.
 */
export function headLine(home: HomeView, credits: CreditsView | null): string {
  const kind = home.kind === "cloud" ? "Cloud's computer" : "Your computer";
  if (home.state.kind === "no_computer") return kind;
  const detail = homeStatus(home, credits).detail;
  return detail ? `${kind} · ${detail}` : kind;
}

/** For a home on a new computer: what went with the one before, in Settings. */
export function newComputer(home: HomeView, now = Date.now()): string | null {
  const before = home.files_gone_before;
  if (before === null) return null;
  const gone = `files from before ${day(before * 1000, { now })} are gone`;
  return `${home.name} has a new computer, so ${gone}.`;
}

/** The id of `home`'s disk row in Settings, for the sidebar's link to it. */
export function diskRow(home: HomeView): string {
  return `disk-${home.id}`;
}

/** Who a chat waits for, while its home doesn't take it yet. */
export function waitedFor(home: HomeView): string {
  return home.state.kind === "no_computer"
    ? `${home.name}'s new computer`
    : home.name;
}
