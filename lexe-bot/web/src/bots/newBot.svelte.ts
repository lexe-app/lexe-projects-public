/** A new bot: the name and ghost a new chat starts as. */

import type {
  DrawnOpening,
  Intent,
  NewBotView,
} from "../../wasm/lexe_bot_wasm.js";
import { navigate } from "../lib/router.svelte";
import { dispatch, onAccountGone } from "../lib/views.svelte";
import { askForBot } from "./makeBot";

/**
 * The bot that the new chat's first message starts, from "New bot" until
 * the person sends that message, presses New chat, or cancels the bot.
 */
export const newBot = $state<{ bot: NewBotView | null }>({ bot: null });

// A lock keeps the new bot; a sign-out or another account drops it.
onAccountGone(() => (newBot.bot = null));

/**
 * Sends `message`, which as a new chat's first starts the new bot, if one
 * waits.
 */
export function sendMessage(
  message: Omit<Extract<Intent, { kind: "send" }>, "kind" | "bot">,
  opening?: DrawnOpening | null,
) {
  const bot = message.chat === null ? newBot.bot : null;
  if (message.chat === null && !bot && opening) {
    const { text, model, effort, names_effort, attachments } = message;
    return dispatch({
      kind: "send_from_opening",
      opening,
      text,
      model,
      effort,
      names_effort,
      attachments,
    });
  }
  dispatch({ kind: "send", ...message, ...(bot && { bot }) });
  if (bot) newBot.bot = null;
}

/**
 * Asks for a new bot's name and ghost, then opens a new chat to start it,
 * and calls `onopen`.
 */
export async function startBot(onopen?: () => void) {
  const bot = await askForBot({
    title: "New bot",
    name: "",
    confirmLabel: "Start",
  });
  if (!bot) return;
  navigate("/");
  newBot.bot = bot;
  onopen?.();
}
