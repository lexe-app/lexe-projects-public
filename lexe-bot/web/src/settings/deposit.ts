/**
 * Settings' "While you're away": the cloud home starts with nobody present
 * only while lexe.cloud's key service holds a copy of its key (a deposit).
 * Each line says no more and no less than the copies let lexe.cloud do.
 */

import type {
  CreditsView,
  DepositView,
  HomeView,
  NotKeptReason,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { day } from "../lib/format";
import { homeStatus } from "../main/homes";

/**
 * The block's lines: the copy on the key host offered now, then each
 * earlier one, which nobody can withdraw. None while there is nothing to
 * say. A line that asks for a wake names the button of `wake`, if one is
 * offered.
 */
export function depositLines(
  settings: SettingsView,
  wake: DepositWake | null,
  now = Date.now(),
): string[] {
  const date = (expiresAt: number) => day(expiresAt * 1000, { now });
  const line = currentLine(settings.deposit, wake?.label ?? null, date);
  const earlier = settings.earlier_deposits.map(
    (copy) =>
      `An earlier copy stays with lexe.cloud until ${date(copy.expires_at)}. ` +
      "It can't be withdrawn.",
  );
  return line ? [line, ...earlier] : earlier;
}

/** A wake the lines offer: of `home`, by a button that says `label`. */
export interface DepositWake {
  home: HomeView;
  label: string;
}

/**
 * The wake the lines offer while the cloud home needs to wake once from this
 * device: the one its row in the sidebar offers, with the row's label.
 */
export function depositWake(
  settings: SettingsView,
  homes: readonly HomeView[],
  credits: CreditsView | null,
): DepositWake | null {
  const { deposit } = settings;
  if (deposit.kind !== "not_kept" || deposit.reason.kind !== "never_opened") {
    return null;
  }
  const home = homes.find((h) => h.kind === "cloud");
  if (!home) return null;
  const action = homeStatus(home, credits).action;
  return action?.kind === "wake" ? { home, label: action.label } : null;
}

/** The copy on the key host offered now, and the label of the wake offered. */
function currentLine(
  deposit: DepositView,
  wake: string | null,
  date: (expiresAt: number) => string,
): string | null {
  switch (deposit.kind) {
    case "no_cloud_home":
    case "checking":
      return null;
    case "kept":
      return (
        `lexe.cloud holds your cloud home's key until ` +
        `${date(deposit.expires_at)}, and can start it for a routine while ` +
        "your devices are away."
      );
    case "working":
      return "Leaving your cloud home's key with lexe.cloud…";
    case "not_kept":
      return notKeptLine(deposit.reason, wake);
  }
}

/** Why the key host offered now holds no copy, and the `wake` offered. */
function notKeptLine(reason: NotKeptReason, wake: string | null): string {
  switch (reason.kind) {
    case "never_opened": {
      const press = wake ? `, or press ${wake}` : "";
      return (
        "Routines can't start your cloud home yet. It needs to wake once " +
        `from this device: send it a message${press}.`
      );
    }
    case "failed":
      return `Couldn't leave the key with lexe.cloud: ${reason.error.message}`;
    case "waiting":
      return (
        "The key is left with lexe.cloud the next time this device connects " +
        "to your cloud home."
      );
  }
}
