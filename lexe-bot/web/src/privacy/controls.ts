import type {
  ChatView,
  CreditsView,
  HomeView,
  ModelChoiceView,
  ModelView,
  PrivacyChangeView,
  PrivacyView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { choices, onFree } from "../lib/models";

export const LOCK_SWITCH = "tee-models-only";

export function allHomesEnforce(homes: HomeView[]): boolean {
  return homes.length > 0 && homes.every((h) => h.enforces_tee_only);
}

/** Only an unlocked, visible preference can override the ordinary default. */
export function unlockedDefault(controls: Controls | null) {
  if (
    !controls ||
    controls.preferences.tee_only ||
    onFree(controls.models, controls.credits)
  ) {
    return null;
  }
  const choice = controls.preferences.unlocked_model;
  return choice.kind === "unset" ? null : choice.model;
}

export function accountControls({
  settings,
  homes,
  credits,
  models,
}: {
  settings: SettingsView | null;
  homes: HomeView[];
  credits: CreditsView | null;
  models: ModelView[];
}): Controls | null {
  if (!settings?.privacy || !allHomesEnforce(homes)) return null;
  return {
    preferences: settings.privacy,
    memory: settings.memory,
    credits,
    models,
    eligible: models.map((m) => m.id),
    home: homes.find((h) => h.selected) ?? null,
    chat: null,
  };
}

/**
 * Replace this snapshot on each chat, history, route or preference revision.
 * The owner supplies eligible IDs and must recheck the snapshot on a request.
 */
export type Controls = Readonly<{
  preferences: PrivacyView;
  memory: boolean;
  credits: CreditsView | null;
  home: HomeView | null;
  models: ModelView[];
  eligible: readonly string[];
  /** The chat's own model, even when missing from the list. */
  chat: Readonly<Pick<ChatView, "id" | "level" | "model">> | null;
}>;

export type Mode = "locked" | "unlocked";
export type AccountChange =
  | PrivacyChangeView
  | { kind: "locked_model"; model: string | null };

type Change =
  | AccountChange
  | { kind: "tee" | "warningOff"; chat: string; model: string }
  | { kind: "confirmed"; chat: string; model: string; skip: boolean };

export type Request<T extends Change = Change> = (
  view: Controls,
  change: T,
) => void;

export function unlockedChoice(
  previous: ModelChoiceView,
  model: string | null,
): ModelChoiceView {
  if (model !== null) return { kind: "fixed", model };
  return previous.kind === "unset"
    ? previous
    : { kind: "last_used", model: previous.model };
}

export function pendingEdit(prefs: PrivacyView) {
  const edit = prefs.last_edit;
  return edit?.outcome.kind === "pending" ? edit.change : null;
}

function fixedModel(prefs: PrivacyView, mode: Mode) {
  if (mode === "locked") {
    return prefs.locked_model_fixed ? prefs.locked_model : null;
  }
  const pending = pendingEdit(prefs);
  const choice =
    pending?.kind === "unlocked_model" ? pending.value : prefs.unlocked_model;
  return choice.kind === "fixed" ? choice.model : null;
}

/** Apply the picker's display rules to the owner's list of choices. */
export function options(view: Controls, mode: Mode | "chat") {
  const { models, preferences, credits, chat, eligible } = view;
  const value = mode === "chat" ? chat?.model : fixedModel(preferences, mode);
  const locked =
    mode === "chat" ? preferences.tee_only !== false : mode === "locked";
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

/** A home's route and the exact next model determine eligibility.
 * The chat's history and the picker's fallback can both differ.
 */
export function sendHold(
  home: HomeView | undefined,
  settings: SettingsView | null,
  models: ModelView[],
  choice: string | null | undefined,
) {
  if (!home?.enforces_tee_only) return null;
  const prefs = settings?.privacy;
  if (prefs && !prefs.tee_only) {
    const pending = pendingEdit(prefs);
    if (pending?.kind !== "tee_only" || !pending.value) return null;
  }
  if (!home.level) return "waiting";
  if (home.level !== "tee") return "route";

  const id = choice ?? settings?.model;
  const matches = models.filter((model) =>
    id == null ? model.default : model.id === id,
  );
  if (matches.length !== 1) return "unknown";
  return matches[0].level === "tee" ? null : "model";
}
