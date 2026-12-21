/**
 * A chat's level, which says who besides the person can read the chat: the
 * lock that shows it, and the words of "Who can read this chat".
 */

import type {
  EnclaveCheckView,
  HomeView,
  ModelView,
  PrivacyLevelView,
} from "../../wasm/lexe_bot_wasm.js";
import { dayAndTime } from "../lib/format";
import { modelsState } from "../settings/verification";
import type { IconName } from "../ui/icons";

/** Each level's rank, the most private first. */
const RANK: Record<PrivacyLevelView, number> = {
  tee: 0,
  zdr: 1,
  unchecked: 2,
};
const ENCLAVE = "The model runs in a hardware enclave at Tinfoil.";
const TOOLS =
  "What the agent's tools read in this chat goes to the same enclave.";

/** "Who can read this chat", at a level on a home. */
export interface Sheet {
  answer: string;
  lines: string[];
  /** Links to Settings' Verification, which shows only Cloud's report. */
  verification: boolean;
}

/** A closed lock for TEE, and an open one for the levels others can read. */
export function levelIcon(level: PrivacyLevelView): IconName {
  return level === "tee" ? "lock" : "lock-open";
}

/** Who can read a chat at `level`, as the sheet answers, for a lock's label. */
export function readers(level: PrivacyLevelView): string {
  return level === "tee" ? "Only you" : "You, and whoever runs the model";
}

/**
 * The level of a turn with `model` on `home`, in a chat at `chat` if it has
 * a level, as the home would record it: the least private of the three. Null
 * while the home's own is unknown.
 */
export function turnLevel(
  model: ModelView,
  home: HomeView | null,
  chat: PrivacyLevelView | null = null,
): PrivacyLevelView | null {
  if (!home?.level) return null;
  const level = lessPrivate(home.level, model.level);
  return chat ? lessPrivate(chat, level) : level;
}

/**
 * The less private of `a` and `b`. A level this version doesn't know ranks
 * as the least private, `unchecked`.
 */
function lessPrivate(
  a: PrivacyLevelView,
  b: PrivacyLevelView,
): PrivacyLevelView {
  const known = (level: PrivacyLevelView) =>
    Object.hasOwn(RANK, level) ? level : "unchecked";
  const x = known(a);
  const y = known(b);
  return RANK[x] >= RANK[y] ? x : y;
}

/** "Who can read this chat" of a chat at `level` on `home`. */
export function whoCanRead(
  level: PrivacyLevelView,
  home: HomeView | undefined,
  now = Date.now(),
): Sheet {
  const name = home?.name ?? "The chat's home";
  const answer = `${readers(level)}.`;
  if (level !== "tee") {
    // An unchecked chat on a home that now checks went unchecked before.
    const sends = level !== "unchecked" || home?.level === "unchecked";
    const went = sends
      ? `${name} sends this chat to the model address it was set up with.`
      : "Earlier messages in this chat went from " +
        `${home?.name ?? "the chat's home"} to the model address it was set ` +
        "up with.";
    return {
      answer,
      lines: [`${went} Nothing was checked there.`],
      verification: false,
    };
  }
  const check = home?.enclave ?? null;
  const enclave =
    check?.state === "direct"
      ? "The model ran in a hardware enclave at Tinfoil. " +
        `${name} now sends to its provider directly, so this chat can't go ` +
        "on there. Start a new chat to go on."
      : `${ENCLAVE} ${name} checks that enclave before sending anything.` +
        lastChecked(name, check, now);
  return {
    answer,
    lines: [enclave, TOOLS],
    verification: home?.kind === "cloud",
  };
}

/**
 * When `name` last checked the models' enclave, or while its checker hasn't
 * verified, the checker's state as Settings' Verification says it, each
 * after a space. Nothing with no report.
 */
function lastChecked(
  name: string,
  check: EnclaveCheckView | null,
  now: number,
): string {
  if (!check) return "";
  if (check.state !== "verified") return ` ${modelsState(check, name)}`;
  const at = dayAndTime(check.report.verified_at, { now });
  return ` It last checked on ${at}.`;
}
