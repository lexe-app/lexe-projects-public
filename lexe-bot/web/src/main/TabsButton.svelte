<script lang="ts">
import { tick } from "svelte";
import Icon from "../ui/Icon.svelte";
import {
  focusTabsButton,
  panelBeside,
  panelShown,
  tabsOf,
  toggleTabs,
} from "./tabs.svelte";

/**
 * The button that shows and hides chat `chat`'s panel, with how many tabs it
 * keeps; with none, it opens a file browser at the chat's home. It is the
 * window's top right control: at the end of the chat's header while the
 * panel is hidden, at the end of the panel's strip while it shows, so that a
 * second click in the same place undoes the first.
 */
let {
  chat,
  home,
  place,
}: {
  chat: string;
  /** The chat's home, where a first tab opens. */
  home: string | undefined;
  place: "chat" | "panel";
} = $props();

const tabs = $derived(tabsOf(chat));
const shown = $derived(panelShown(tabs));
const count = $derived(tabs.tabs.length);
let button = $state<HTMLButtonElement>();

async function onclick() {
  // A first tab takes the focus itself.
  const refocus = count > 0 && document.activeElement === button;
  toggleTabs(chat, home);
  if (!refocus) return;
  // Beside the chat, the button in the other place has the focus, at the
  // same spot. Over it, the panel's dialog moves the focus itself.
  await tick();
  if (panelBeside(tabs)) focusTabsButton("panel");
  else if (!shown) focusTabsButton("chat");
}
</script>

<button
  bind:this={button}
  type="button"
  class={["ghost sm tabs-toggle", shown && "on"]}
  data-place={place}
  aria-label={shown ? "Hide tabs" : "Show tabs"}
  title={shown ? "Hide tabs" : "Show tabs"}
  {onclick}
>
  <!-- The icon last, so that it stays put as the count comes and goes. -->
  {#if count}
    <span class="count" aria-hidden="true">
      {count}<span class="word">{count === 1 ? " tab" : " tabs"}</span>
    </span>
  {/if}
  <Icon name="panel" size={16} />
</button>

<style>
  /* Pressed while the panel shows. */
  .tabs-toggle {
    flex: none;
    gap: var(--space-1);
    min-width: 2rem;
    padding: 0 var(--space-2);
  }

  .tabs-toggle.on {
    background: var(--surface-2);
    color: var(--text-strong);
  }

  .count {
    font-variant-numeric: tabular-nums;
    white-space: pre;
  }

  /* The count alone on a phone. By the window's width, not the header's,
     so that the button is the same in either place. */
  @media (max-width: 479px) {
    .word {
      display: none;
    }
  }
</style>
