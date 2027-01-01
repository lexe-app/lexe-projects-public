<script lang="ts">
import type { Snippet } from "svelte";
import { views } from "../lib/views.svelte";
import { HOST_FAILED, hostFailed } from "../settings/verification";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { homeIcon } from "./homes";
import {
  chatsMark,
  homeMark,
  type Mark,
  type NavLink,
  type StripTarget,
} from "./sidebar";

/**
 * The collapsed sidebar: a strip of the buttons that are used without reading
 * a list, each marked with what the open sidebar would say there. `Sidebar`
 * shares its links and its actions with it. A button's tooltip is its name,
 * then the words its mark stands for.
 */
let {
  links,
  newOpen,
  creditsOpen,
  onfollow,
  onnewchat,
  onexpand,
  account,
}: {
  links: NavLink[];
  /** Whether a new chat shows. */
  newOpen: boolean;
  creditsOpen: boolean;
  onfollow: (e: MouseEvent, path: string) => void;
  onnewchat: (e: MouseEvent) => void;
  /** Expands the sidebar, for what the button pressed stands for. */
  onexpand: (to: StripTarget) => void;
  /** The account's button and its menu. */
  account: Snippet;
} = $props();

const id = $props.id();
let strip: HTMLElement;
/** The button whose tooltip shows. */
let tipped = $state.raw<Element | null>(null);
/** The tooltip, and how far down the strip its button's middle is. */
let tip = $state.raw<ReturnType<typeof tipOf> | null>(null);

const news = $derived(chatsMark(views.chats));

/** Shows the tooltip of the button that `e` is on, unless its menu is open. */
function showTip(e: Event) {
  const button = (e.target as Element).closest("a, button");
  const labelled = button?.hasAttribute("aria-label");
  tipped = labelled && button?.ariaExpanded !== "true" ? button : null;
}

function hideTip() {
  tipped = null;
}

// Again as a mark changes while its button's tooltip shows.
$effect(() => {
  void [news, views.homes, views.settings, views.session];
  tip = tipped && tipOf(tipped);
});

/** The words of `button`'s tooltip, and where it goes. */
function tipOf(button: Element) {
  const notes = button.getAttribute("aria-describedby")?.split(" ") ?? [];
  const box = button.getBoundingClientRect();
  return {
    label: button.ariaLabel,
    note: notes
      .map((note) => document.getElementById(note)?.textContent)
      .join(", "),
    at: box.top + box.height / 2 - strip.getBoundingClientRect().top,
  };
}
</script>

<!-- A mark at an icon's upper corner, or its lower: a dot, or for work under
way a spinner. -->
{#snippet mark(kind: Mark["kind"], low = false)}
  <span class={["mark", kind, low && "low"]}>
    {#if kind === "busy"}<Spinner size={10} />{/if}
  </span>
{/snippet}

<!-- The pointer and Tab only show and hide the tooltip. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- biome-ignore lint/a11y/noStaticElementInteractions: as above. -->
<div
  class="strip"
  bind:this={strip}
  onpointerover={(e) => e.pointerType === "mouse" && showTip(e)}
  onpointerleave={hideTip}
  onkeyup={(e) => e.key === "Tab" && showTip(e)}
  onfocusout={hideTip}
  onclick={hideTip}
  onkeydown={(e) => e.key === "Escape" && hideTip()}
>
  <div class="head">
    <button
      type="button"
      class="ghost item sidebar-toggle"
      aria-label="Expand sidebar"
      aria-describedby={news ? `${id}-news` : undefined}
      onclick={() => onexpand("toggle")}
    >
      <Icon name="panel-left" size={16} />
      {#if news}
        {@render mark(news.kind)}
        <span id="{id}-news" hidden>{news.words}</span>
      {/if}
    </button>
  </div>

  <div class="list" onscrollcapture={hideTip}>
    <div class="pages">
      <a
        class="item"
        href="/"
        aria-label="New chat"
        aria-current={newOpen ? "page" : undefined}
        onclick={onnewchat}
      >
        <Icon name="plus" size={16} />
      </a>
      <button
        type="button"
        class="ghost item"
        aria-label="Search chats"
        onclick={() => onexpand("search")}
      >
        <Icon name="search" size={16} />
      </button>
      {#each links as link (link.href)}
        <a
          class="item"
          href={link.href}
          aria-label={link.label}
          aria-current={link.current ? "page" : undefined}
          onclick={(e) => onfollow(e, link.href)}
        >
          <Icon name={link.icon} size={16} />
        </a>
      {/each}
    </div>

    <div class="homes">
      {#each views.homes as home (home.id)}
        {@const state = homeMark(
          home,
          views.credits,
          hostFailed(views.settings, home) ? HOST_FAILED : null,
        )}
        <button
          type="button"
          class="ghost item"
          aria-label={home.name}
          aria-describedby="{id}-{home.id}"
          onclick={() => onexpand({ home: home.id })}
        >
          <Icon name={homeIcon(home)} size={18} />
          {@render mark(state.kind, true)}
          <span id="{id}-{home.id}" hidden>{state.words}</span>
        </button>
      {/each}
    </div>
  </div>

  <div class="foot">
    {#if views.credits}
      <a
        class="item"
        href="/credits"
        aria-label="Credits"
        aria-current={creditsOpen ? "page" : undefined}
        onclick={(e) => onfollow(e, "/credits")}
      >
        <Icon name="coins" size={16} />
      </a>
    {/if}
    {@render account()}
  </div>

  {#if tip}
    <div class="tip" style:top="{tip.at}px" aria-hidden="true">
      {tip.label}
      {#if tip.note}<span class="note">{tip.note}</span>{/if}
    </div>
  {/if}
</div>

<style>
  .strip {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    padding: var(--space-3) var(--space-2) var(--space-2);
  }

  /* As tall as the open sidebar's, so that its button stands level. */
  .head {
    display: flex;
    flex: none;
    align-items: center;
    height: 2.5rem;
  }

  /* Between the head and the foot, which stay in place. The homes scroll in
     it, and in a window too short for the buttons over them, all of it. */
  .list {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    margin-right: calc(-1 * var(--space-2));
    padding: var(--space-1) var(--space-2) 0 0;
    overflow-y: auto;
    scrollbar-width: none;
  }

  .item {
    /* What is under its mark. */
    --under: var(--bg-sidebar);
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 2.25rem;
    height: 2.25rem;
    padding: 0;
    border: 0;
    border-radius: var(--radius);
    color: var(--text);
  }

  /* Within the list, which would cut it. */
  .item:focus-visible {
    outline-offset: -2px;
  }

  .item:hover,
  .item[aria-current="page"] {
    --under: var(--surface-2);
    background: var(--surface-2);
    color: var(--text-strong);
  }

  .pages,
  .homes,
  .foot {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .pages {
    flex: none;
    padding-bottom: var(--space-3);
  }

  /* With the foot, at the bottom, as in the open sidebar. Out to the strip's
     edge, to keep a scrollbar off the icons. At least one and a half show, as
     a hint of the rest. */
  .homes {
    min-height: 3.5rem;
    margin-top: auto;
    margin-right: calc(-1 * var(--space-2));
    overflow: hidden auto;
    scrollbar-width: thin;
  }

  .foot {
    flex: none;
    padding-top: var(--space-4);
  }

  .foot :global(.account) {
    position: relative;
    width: 2.25rem;
    height: 2.25rem;
    padding: 0;
    border-radius: var(--radius);
  }

  .foot :global(.account.current) {
    background: var(--surface-3);
  }

  .foot :global(.items) {
    top: auto;
    right: auto;
    bottom: calc(100% + var(--space-1));
    left: 0;
  }

  /* On its icon's corner, cut out of it by a ring of the strip's colour. */
  .mark {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--mark);
    box-shadow: 0 0 0 2px var(--under);
  }

  .mark.new {
    --mark: var(--accent);
  }

  /* Grey, as its pill in the open sidebar. */
  .mark.asks {
    --mark: var(--text-muted);
  }

  .mark:is(.you, .warn) {
    --mark: var(--warn-text);
  }

  .mark.bad {
    --mark: var(--bad);
  }

  .mark.online {
    --mark: var(--ok);
  }

  .mark.low {
    top: auto;
    bottom: 6px;
  }

  .mark.low.busy {
    bottom: 2px;
  }

  .mark.off {
    border: 1.5px solid var(--text-muted);
    background: var(--under);
  }

  /* Further out, as it is larger, to leave its icon whole. */
  .mark.busy {
    top: 2px;
    right: 2px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 10px;
    height: 10px;
    background: var(--under);
    box-shadow: 0 0 0 1px var(--under);
    color: var(--accent);
  }

  /* Beside its button, over the page. The first waits a moment; from there
     it moves with the pointer at once. */
  .tip {
    position: absolute;
    left: calc(100% + var(--space-1));
    z-index: 20;
    padding: var(--space-1) var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    box-shadow: var(--shadow-md);
    color: var(--text-strong);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
    white-space: nowrap;
    pointer-events: none;
    transform: translateY(-50%);
    animation: fade-in var(--dur-fast) var(--ease) 300ms backwards;
  }

  .note {
    margin-left: var(--space-1);
    color: var(--text-muted);
    font-weight: 400;
  }
</style>
