<script lang="ts">
import { onMount } from "svelte";
import type { HomeView, PrivacyLevelView } from "../../wasm/lexe_bot_wasm.js";
import { openSettings } from "../settings/open";
import { settingsPath } from "../settings/sections";
import Icon from "../ui/Icon.svelte";
import { levelIcon, whoCanRead } from "./level";

/**
 * A modal dialog, "Who can read this chat", of a chat at `level` on `home`.
 * It opens on mount and calls `onclose` once closed, by Close, Escape, a
 * click outside or Back, with focus back on `opener`, the chat's lock, which
 * a click in Safari doesn't focus.
 */
let {
  level,
  home,
  opener,
  onclose,
}: {
  level: PrivacyLevelView;
  home: HomeView | undefined;
  opener: HTMLElement | undefined;
  onclose: () => void;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
const sheet = $derived(whoCanRead(level, home));

onMount(() => dialog.showModal());

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog) dialog.close();
}
</script>

<svelte:window onpopstate={() => dialog.close()} />

<!-- The click is on the backdrop; Escape closes a dialog by itself. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  aria-labelledby={id}
  onclick={closeOnBackdrop}
  onclose={() => {
    opener?.focus();
    onclose();
  }}
>
  <div class="panel">
    <button
      type="button"
      class="ghost icon close"
      aria-label="Close"
      onclick={() => dialog.close()}
    >
      <Icon name="x" size={18} />
    </button>
    <h2 {id}>Who can read this chat</h2>
    <p class="answer">
      <Icon name={levelIcon(level)} size={18} />
      {sheet.answer}
    </p>
    {#each sheet.lines as line}
      <p>{line}</p>
    {/each}
    {#if sheet.verification}
      <a
        href={settingsPath("verification")}
        onclick={(e) =>
          openSettings(e, "verification", { onfollow: () => dialog.close() })}
      >
        What was checked
      </a>
    {/if}
  </div>
</dialog>

<style>
  /* app.css styles `dialog`; the padding moves inside, so a click on the
   * dialog element itself is a click on the backdrop. */
  dialog {
    padding: 0;
  }

  .panel {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-6);
  }

  h2 {
    padding-right: var(--space-8);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  p {
    margin: 0;
  }

  /* The answer the dialog opened for; its lock as large as its words. */
  .answer {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-strong);
    font-size: var(--fs-lg);
    font-weight: var(--fw-strong);
  }

  a {
    align-self: flex-start;
  }

  .close {
    position: absolute;
    top: var(--space-3);
    right: var(--space-3);
  }

  @media (max-width: 639px) {
    .panel {
      padding: var(--space-5) var(--space-4);
    }

    /* A 44 px tap at the same drawn size: 5 px past each side of the
       34 px inside the button's border. */
    .close::after {
      content: "";
      position: absolute;
      inset: -5px;
    }
  }
</style>
