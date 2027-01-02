/** Intents that ask the user first. */

import type { SettingsView } from "../../wasm/lexe_bot_wasm.js";
import { routinesDeleted, routinesOf } from "../bots/bots";
import { confirmDialog } from "../ui/confirm";
import { day } from "./format";
import { dispatch, erasesDeleted, onChatGone, views } from "./views.svelte";

/**
 * Deletes `chat`, once the user confirms. Only while lexe.bot erases deleted
 * chats does the dialog say it is erased, and can't be undone. A bot's
 * routines go with it, and the dialog says so.
 */
export async function deleteChat(chat: { id: string; title: string }) {
  const removed = erasesDeleted()
    ? "The chat is erased from all your devices and from lexe.bot's " +
      "server, and can't be undone. What the agent did stays done."
    : "The chat is removed from all your devices. What the agent did " +
      "stays done.";
  const bot = views.bots && views.chats.find((c) => c.id === chat.id)?.bot;
  const deleted =
    bot && routinesDeleted(routinesOf(views.routines, chat.id).length);
  const ok = await confirmDialog({
    title: `Delete “${chat.title}”?`,
    body: deleted ? `${removed} ${deleted}` : removed,
    confirmLabel: "Delete",
  });
  if (ok) dispatch({ kind: "delete", chat: chat.id });
}

/**
 * Ends incognito chat `chat`, once the user confirms. One that ends meanwhile,
 * as at a lock, takes the question with it.
 */
export async function endIncognito(chat: string) {
  const ended = Promise.withResolvers<boolean>();
  const stop = onChatGone((gone) => {
    if (gone === chat) ended.resolve(false);
  });
  const ok = await confirmDialog({
    title: "End this incognito chat?",
    body:
      "Its messages and drafts will disappear. Actions the agent already " +
      "took stay done.",
    confirmLabel: "End incognito chat",
    settled: ended.promise,
  });
  stop();
  if (ok) dispatch({ kind: "end_incognito", chat });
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
      "Resetting removes your account from this browser and signs you out. " +
      "Nothing in your account is deleted. To sign in again you need your " +
      "account number and your password. Messages that hadn't been sent " +
      "from here are lost.",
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
    `lexe.cloud holds Cloud's key until ${day(deposit.expires_at * 1000)}, ` +
    "so your routines keep running. To stop your routines, turn the " +
    "routines off first."
  );
}
