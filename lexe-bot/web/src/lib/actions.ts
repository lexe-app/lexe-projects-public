/** Intents that ask the user first. */

import type { SettingsView } from "../../wasm/lexe_bot_wasm.js";
import { confirmDialog } from "../ui/confirm";
import { day } from "./format";
import { dispatch, erasesDeleted, views } from "./views.svelte";

/**
 * Deletes `chat`, once the user confirms. Only while lexe.bot erases deleted
 * chats does the dialog say it is erased, and can't be undone.
 */
export async function deleteChat(chat: { id: string; title: string }) {
  const ok = await confirmDialog({
    title: `Delete “${chat.title}”?`,
    body: erasesDeleted()
      ? "It is erased from all your devices and from our servers, and can't " +
        "be undone. What the agent did stays done."
      : "It goes from all your devices. What the agent did stays done.",
    confirmLabel: "Delete",
  });
  if (ok) dispatch({ kind: "delete", chat: chat.id });
}

/**
 * Signs out of this device, once the user confirms. The account's `email`,
 * if it has one, signs it back in as its number does.
 */
export async function signOut(email: string | null) {
  const back = email
    ? "To sign back in, you'll need your password, and your email or " +
      "account number."
    : "To sign back in, you'll need your account number and password.";
  const kept = keptLine(views.settings);
  const ok = await confirmDialog({
    title: "Sign out of this device?",
    body: kept ? `${back} ${kept}` : back,
    confirmLabel: "Sign out",
  });
  if (ok) dispatch({ kind: "sign_out" });
}

/**
 * Forgets all this browser keeps, which it couldn't read, and signs out,
 * once the user confirms: whether they did.
 */
export async function resetDevice(): Promise<boolean> {
  const ok = await confirmDialog({
    title: "Reset this browser?",
    body:
      "It forgets your account here and signs you out. Nothing in your " +
      "account is deleted. To sign in again you need your account number " +
      "and your password. Messages that hadn't been sent from here are lost.",
    confirmLabel: "Reset",
  });
  if (ok) dispatch({ kind: "reset_device" });
  return ok;
}

/**
 * The sentence that routines keep running with every device signed out,
 * while lexe.cloud holds the cloud home's key; else null.
 */
function keptLine(settings: SettingsView | null): string | null {
  const deposit = settings?.deposit;
  if (deposit?.kind !== "kept") return null;
  return (
    "Your routines keep running: lexe.cloud holds your cloud home's key " +
    `until ${day(deposit.expires_at * 1000)}. To stop them, turn your ` +
    "routines off first."
  );
}
