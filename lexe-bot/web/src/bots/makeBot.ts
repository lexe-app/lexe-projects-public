/** Making a chat a bot and a bot a chat again, as the person says. */

import { mount, unmount } from "svelte";
import type { NewBotView } from "../../wasm/lexe_bot_wasm.js";
import { chatPath, navigate } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import { routinesDeleted, routinesOf } from "./bots";
import MakeBotDialog from "./MakeBotDialog.svelte";

/**
 * Asks for a bot's name, from `name`, and its ghost, from the one a picker
 * suggests: the bot asked for, or null if cancelled.
 */
export function askForBot(options: {
  title: string;
  name: string;
  confirmLabel: string;
}): Promise<NewBotView | null> {
  const bots = views.bots;
  if (!bots) return Promise.resolve(null);
  return new Promise((resolve) => {
    const dialog = mount(MakeBotDialog, {
      target: document.body,
      props: {
        ...options,
        ...bots.free_ghost,
        colors: bots.offered_colors,
        shapes: bots.offered_shapes,
        maxName: bots.max_name_chars,
        onclose: (bot: NewBotView | null) => {
          unmount(dialog);
          resolve(bot);
        },
      },
    });
  });
}

/**
 * Makes `chat` a bot, with the name and ghost the person picks. False if the
 * person cancels.
 */
export async function makeBot(chat: { id: string; title: string }) {
  const bot = await askForBot({
    title: "Make this a bot",
    name: chat.title,
    confirmLabel: "Make it a bot",
  });
  if (!bot) return false;
  const name = bot.name === chat.title ? null : bot.name;
  dispatch({ kind: "set_bot", chat: chat.id, name, ...bot.ghost, pin: null });
  return true;
}

/**
 * Makes the bot `chat` a chat again, once the person confirms, and opens
 * the chat.
 */
export async function endBot(chat: { id: string; title: string }) {
  const count = routinesOf(views.routines, chat.id).length;
  const deleted = routinesDeleted(count);
  const kept = "Keeps the conversation.";
  const ok = await confirmDialog({
    title: `Make “${chat.title}” a chat again?`,
    body: deleted ? `${kept} ${deleted}` : kept,
    confirmLabel: "Make it a chat",
    danger: count > 0,
  });
  if (!ok) return;
  dispatch({ kind: "end_bot", chat: chat.id });
  navigate(chatPath(chat.id), { replace: true });
}
