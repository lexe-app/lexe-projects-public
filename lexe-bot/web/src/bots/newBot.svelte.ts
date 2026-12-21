/** A new bot: the name and ghost a new chat starts as. */

import type { NewBotView } from "../../wasm/lexe_bot_wasm.js";
import { navigate } from "../lib/router.svelte";
import { askForBot } from "./makeBot";

/**
 * The bot that the new chat's first message starts, from "New bot" until
 * the new chat's page is left.
 */
export const newBot = $state<{ bot: NewBotView | null }>({ bot: null });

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
