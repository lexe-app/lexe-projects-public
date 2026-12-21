<script lang="ts">
import { onDestroy, type Snippet } from "svelte";
import type {
  GhostColor,
  GhostShape,
  Intent,
} from "../../wasm/lexe_bot_wasm.js";
import RenameField from "../chat/RenameField.svelte";
import { day } from "../lib/format";
import { chatPath, followLink } from "../lib/router.svelte";
import { awaitsSync, dispatch, views } from "../lib/views.svelte";
import Routines from "../routines/Routines.svelte";
import BotGhost from "../ui/BotGhost.svelte";
import Icon from "../ui/Icon.svelte";
import { chatAgainLine, routinesOf } from "./bots";
import GhostPicker from "./GhostPicker.svelte";
import { endBot } from "./makeBot";

/**
 * A bot's page: its ghost and name, which the person can change, its pin,
 * and its routines.
 */
let {
  chat,
  menuButton,
}: {
  /** The bot's chat. */
  chat: string;
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
} = $props();

const id = $props.id();
const summary = $derived(views.chats.find((c) => c.id === chat));
const bot = $derived(summary?.bot ?? null);
const home = $derived(views.homes.find((h) => h.id === summary?.home));
const routines = $derived(routinesOf(views.routines, chat));
/** The name's field shows, to rename the bot. */
let renaming = $state(false);
/**
 * The ghost picked and not yet asked for, which is asked for 600 ms after
 * the last pick, so that each arrow key doesn't wake the home, or at once as
 * the page goes.
 */
let picked = $state<{ color?: GhostColor; shape?: GhostShape } | null>(null);
let pickTimer: ReturnType<typeof setTimeout> | undefined;
const ghost = $derived({
  color: picked?.color ?? bot?.color ?? null,
  shape: picked?.shape ?? bot?.shape ?? null,
});

/** Changes the bot by `change`, the rest of it as it is. */
function set(change: Partial<Extract<Intent, { kind: "set_bot" }>>) {
  const kept = { name: null, color: null, shape: null, pin: null };
  dispatch({ kind: "set_bot", chat, ...kept, ...change });
}

function pick(change: { color?: GhostColor; shape?: GhostShape }) {
  picked = { ...picked, ...change };
  clearTimeout(pickTimer);
  pickTimer = setTimeout(sendPicked, 600);
}

function sendPicked() {
  clearTimeout(pickTimer);
  if (picked) set(picked);
  picked = null;
}

onDestroy(sendPicked);
</script>

<div class="bot-page">
  <header class="bot-head">
    {@render menuButton?.()}
    {#if summary}
      <a
        class="back"
        href={chatPath(chat)}
        onclick={(e) => followLink(e, chatPath(chat))}
      >
        <Icon name="chevron-left" size={16} /> Back to the chat
      </a>
    {/if}
  </header>

  <div class="sections">
    {#if summary && bot}
      <div class="hero">
        <BotGhost color={ghost.color} shape={ghost.shape} size={80} />
        <div class="who">
          <div class="name">
            {#if renaming}
              <RenameField chat={summary} ondone={() => (renaming = false)} />
            {:else}
              <h1>{summary.title}</h1>
              <button
                type="button"
                class="ghost icon sm"
                aria-label="Rename bot"
                title="Rename"
                onclick={() => (renaming = true)}
              >
                <Icon name="pencil" size={16} />
              </button>
            {/if}
            <button
              type="button"
              class="ghost sm"
              onclick={() => set({ pin: bot.pin === null })}
            >
              <Icon name="pin" size={16} />
              {bot.pin === null ? "Pin to top" : "Unpin"}
            </button>
          </div>
          <p class="since">
            A bot since {day(bot.since)}{home ? `, on ${home.name}` : ""}
          </p>
          {#if bot.pending}
            <p class="pending">
              Not saved yet. Waiting for {home?.name ?? "its home"}.
            </p>
          {/if}
        </div>
      </div>

      {#if views.bots}
        <GhostPicker
          color={ghost.color}
          shape={ghost.shape}
          colors={views.bots.offered_colors}
          shapes={views.bots.offered_shapes}
          oncolor={(color) => pick({ color })}
          onshape={(shape) => pick({ shape })}
        />
      {/if}

      <section class="routines" aria-labelledby="{id}-routines">
        <h2 id="{id}-routines">Routines</h2>
        <Routines {routines} bot={summary} label="Routines" />
      </section>

      <section class="end">
        <button
          type="button"
          class="ghost"
          aria-describedby="{id}-end"
          onclick={() => endBot(summary)}
        >
          Make it a chat again
        </button>
        <p id="{id}-end" class="end-line">
          {chatAgainLine(routines.length)}
        </p>
      </section>
    {:else if summary}
      <p class="none">This chat isn't a bot.</p>
    {:else}
      <p class="none">
        {awaitsSync(chat)
          ? "Loading…"
          : "This bot isn't here. It may be deleted."}
      </p>
    {/if}
  </div>
</div>

<style>
  .bot-page {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
  }

  .bot-head {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-5);
  }

  .back {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
    text-decoration: none;
  }

  .back:hover {
    text-decoration: underline;
  }

  .sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    width: 100%;
    max-width: 40rem;
    margin: 0 auto;
    padding: var(--space-4) var(--gutter) var(--space-12);
  }

  .hero {
    display: flex;
    gap: var(--space-5);
    align-items: center;
  }

  .who {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .name {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-2);
    align-items: center;
  }

  .name h1 {
    min-width: 0;
    overflow-wrap: anywhere;
    font-size: var(--fs-2xl);
    font-weight: var(--fw-strong);
  }

  .since,
  .pending {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .routines {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .routines h2 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .none {
    color: var(--text-muted);
  }

  .end {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    align-items: flex-start;
    padding-top: var(--space-6);
    border-top: 1px solid var(--border);
  }

  .end button {
    margin-left: calc(-1 * var(--space-3));
  }

  .end-line {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
</style>
