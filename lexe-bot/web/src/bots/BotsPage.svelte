<script lang="ts">
import type { Snippet } from "svelte";
import { botPath, chatPath, followLink } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import Routines from "../routines/Routines.svelte";
import BotGhost from "../ui/BotGhost.svelte";
import Icon from "../ui/Icon.svelte";
import { botsOf, looseRoutines, routineLine, routinesOf } from "./bots";
import { startBot } from "./newBot.svelte";

/**
 * The Bots page: every bot, with its routines and what each did last, and
 * the routines in no bot, with the form that edits them. While there are
 * no bots, it is the page of those routines.
 */
let {
  menuButton,
  cloudKey,
}: {
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
  /** The status of Cloud's key for running while the user is away. */
  cloudKey?: Snippet;
} = $props();

const id = $props.id();
const bots = $derived(botsOf(views.chats));
const loose = $derived(looseRoutines(views.routines, views.chats));
const routinesOnly = $derived(!bots.length && loose.length > 0);
</script>

<div class="bots-page">
  <header class="bots-head">
    {@render menuButton?.()}
    <h1>{routinesOnly ? "Routines" : "All bots"}</h1>
    <button type="button" class="ghost sm new-bot" onclick={() => startBot()}>
      <Icon name="plus" size={16} /> New bot
    </button>
  </header>

  <div class="sections">
    {@render cloudKey?.()}
    {#if bots.length}
      <ul class="bots" aria-label="Your bots">
        {#each bots as chat (chat.id)}
          {@const path = botPath(chat.id)}
          {@const routines = routinesOf(views.routines, chat.id)}
          <li>
            <div class="bot">
              <BotGhost
                color={chat.bot.color}
                shape={chat.bot.shape}
                size={36}
              />
              <span class="text">
                <a
                  class="name"
                  href={path}
                  onclick={(e) => followLink(e, path)}
                >
                  {chat.title}
                  {#if chat.unread}
                    <span class="dot" title="New reply"></span>
                    <span class="sr-only">(new reply)</span>
                  {/if}
                </a>
                {#each routines as routine (routine.id)}
                  {@const { line, waitsIn } = routineLine(routine)}
                  <span class="routine">
                    <span class="routine-name">
                      {routine.name || routine.prompt}
                    </span>
                    {#if waitsIn}
                      {@const chatAt = chatPath(waitsIn)}
                      <a
                        class="waits"
                        href={chatAt}
                        onclick={(e) => followLink(e, chatAt)}
                      >
                        {line}
                      </a>
                    {:else}
                      <span class="ran">{line}</span>
                    {/if}
                  </span>
                {:else}
                  <span class="ran">No routines</span>
                {/each}
              </span>
            </div>
          </li>
        {/each}
      </ul>
    {:else if routinesOnly}
      <div class="loose">
        <Routines routines={loose} label="Your routines" adds={false} />
        <p class="lead">
          Make a chat a bot from its menu, and its routines run there.
        </p>
      </div>
    {:else}
      <p class="none">
        No bots yet. Make one with New bot, or make a chat a bot from its menu.
      </p>
    {/if}

    {#if bots.length && loose.length}
      <section class="loose" aria-labelledby="{id}-loose">
        <h2 id="{id}-loose">Not in a bot yet</h2>
        <p class="lead">
          These routines run as before, in no bot.
        </p>
        <Routines routines={loose} label="Routines in no bot" adds={false} />
      </section>
    {/if}
  </div>
</div>

<style>
  .bots-page {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
  }

  .bots-head {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-5);
  }

  .bots-head h1 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .new-bot {
    margin-left: auto;
  }

  .sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    width: 100%;
    max-width: 40rem;
    margin: 0 auto;
    padding: var(--space-4) var(--gutter) var(--space-12);
  }

  .bots {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bots li + li {
    border-top: 1px solid var(--border);
  }

  .bot {
    position: relative;
    display: flex;
    gap: var(--space-4);
    align-items: flex-start;
    padding: var(--space-4) var(--space-3);
    border-radius: var(--radius);
    color: var(--text);
  }

  .bot:hover {
    background: var(--surface-2);
  }

  /* The name's link takes the whole row, under a waiting routine's link. */
  .name::after {
    position: absolute;
    inset: 0;
    border-radius: var(--radius);
    content: "";
  }

  .name:focus-visible {
    outline: none;
  }

  .name:focus-visible::after {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }

  .waits {
    position: relative;
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .name {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-strong);
    font-weight: var(--fw-label);
    text-decoration: none;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
  }

  .routine {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--space-2);
    font-size: var(--fs-sm);
  }

  .routine-name {
    color: var(--text-2);
  }

  .ran {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .loose {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .loose h2 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .lead,
  .none {
    color: var(--text-2);
  }
</style>
