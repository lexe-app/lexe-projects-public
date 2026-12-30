import type {
  ChatView,
  CreditsView,
  HomeView,
  ModelView,
} from "../../wasm/lexe_bot_wasm.js";
import { choices, onFree } from "../lib/models";

export interface Preferences {
  teeOnly: boolean;
  nonTeeMemory: boolean;
  warnOnSwitch: boolean;
  /** A null choice follows the last model used in that mode. */
  locked: string | null;
  unlocked: string | null;
}

export const initialPreferences: Readonly<Preferences> = {
  teeOnly: true,
  nonTeeMemory: false,
  warnOnSwitch: true,
  locked: null,
  unlocked: null,
};

/**
 * Replace this snapshot on each chat, history, route or preference revision.
 * The owner supplies eligible IDs and must recheck the snapshot on a request.
 */
export type PrivacyView = Readonly<{
  preferences: Readonly<Preferences>;
  memory: boolean;
  credits: CreditsView | null;
  home: HomeView | null;
  models: ModelView[];
  eligible: readonly string[];
  /** The chat's own model, even when missing from the list. */
  chat: Readonly<Pick<ChatView, "id" | "level" | "model">> | null;
}>;

export type Mode = "locked" | "unlocked";
export type Change =
  | { kind: "teeOnly" | "nonTeeMemory"; value: boolean }
  | { kind: "restore" }
  | { kind: "default"; mode: Mode; model: string | null }
  | { kind: "tee" | "warningOff"; chat: string; model: string }
  | { kind: "confirmed"; chat: string; model: string; skip: boolean };

export type Request = (view: PrivacyView, change: Change) => void;

/** Apply the picker's display rules to the owner's list of choices. */
export function options(view: PrivacyView, mode: Mode | "chat") {
  const { models, preferences, credits, chat, eligible } = view;
  const value = mode === "chat" ? chat?.model : preferences[mode];
  const locked =
    mode === "chat" ? preferences.teeOnly !== false : mode === "locked";
  const free = onFree(models, credits);
  const allowed = models.filter((m) => m.with_plan === null);
  const single =
    free && allowed.length === 1 && allowed[0].level === "tee"
      ? allowed[0].id
      : undefined;

  const ids = new Set<string>();
  const duplicates = new Set<string>();
  for (const { id } of models) {
    if (ids.has(id)) duplicates.add(id);
    ids.add(id);
  }

  const known = (m: ModelView) =>
    !!m.id && !duplicates.has(m.id) && (m.level === "tee" || m.level === "zdr");
  const selected = models.find((m) => m.id === value && known(m));
  const listed = choices(models, value ?? null, single).filter(
    (m) => known(m) && (!locked || m.level === "tee"),
  );
  const selectable = (model: ModelView) =>
    !!credits &&
    model.with_plan === null &&
    (!free || (mode === "chat" && model.id === single)) &&
    eligible.includes(model.id);

  return {
    value,
    selected,
    listed,
    available: listed.filter(selectable),
    defaultsDisabled: free || !credits,
  };
}
