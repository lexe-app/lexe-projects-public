<script lang="ts">
import { onMount, untrack } from "svelte";
import type {
  GhostColor,
  GhostShape,
  NewBotView,
} from "../../wasm/lexe_bot_wasm.js";
import BotGhost from "../ui/BotGhost.svelte";
import GhostPicker from "./GhostPicker.svelte";

/**
 * A modal that asks for a bot's name and ghost, opening on mount, and calls
 * `onclose` once, with the bot asked for, or null if cancelled. Escape, a
 * click outside and Back cancel. Usually opened through `askForBot()` in
 * `./makeBot`.
 */
let {
  title,
  name: initial,
  color: initialColor,
  shape: initialShape,
  colors,
  shapes,
  maxName,
  confirmLabel,
  onclose,
}: {
  title: string;
  /** The name the field starts with. */
  name: string;
  /** The ghost the pickers start on. */
  color: GhostColor;
  shape: GhostShape;
  colors: GhostColor[];
  shapes: GhostShape[];
  /** The most characters the name may hold. */
  maxName: number;
  confirmLabel: string;
  onclose: (bot: NewBotView | null) => void;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let field: HTMLInputElement;
// The fields start from the props, then are the person's.
let name = $state(untrack(() => initial));
let color = $state(untrack(() => initialColor));
let shape = $state(untrack(() => initialShape));
let made: NewBotView | null = null;

onMount(() => {
  dialog.showModal();
  field.focus();
  field.select();
});

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog) dialog.close();
}

function onsubmit(e: SubmitEvent) {
  e.preventDefault();
  const trimmed = name.trim();
  if (!trimmed) return;
  made = { name: trimmed, ghost: { color, shape } };
  dialog.close();
}
</script>

<svelte:window onpopstate={() => dialog.close()} />

<!-- The click is on the backdrop; Escape closes a dialog by itself. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  aria-labelledby="{id}-title"
  onclick={closeOnBackdrop}
  onclose={() => onclose(made)}
>
  <form class="panel" {onsubmit}>
    <div class="head">
      <BotGhost {color} {shape} size={44} />
      <h2 id="{id}-title">{title}</h2>
    </div>
    <div class="field">
      <label for="{id}-name">Name</label>
      <input
        id="{id}-name"
        maxlength={maxName}
        placeholder="Shopper"
        bind:this={field}
        bind:value={name}
      />
    </div>
    <GhostPicker
      {color}
      {shape}
      {colors}
      {shapes}
      oncolor={(picked) => (color = picked)}
      onshape={(picked) => (shape = picked)}
    />
    <div class="buttons">
      <button type="button" class="ghost" onclick={() => dialog.close()}>
        Cancel
      </button>
      <button type="submit" disabled={!name.trim()}>{confirmLabel}</button>
    </div>
  </form>
</dialog>

<style>
  /* app.css styles `dialog`; the padding moves inside, so a click on the
   * dialog element itself is a click on the backdrop. */
  dialog {
    padding: 0;
  }

  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    padding: var(--space-6);
  }

  .head {
    display: flex;
    gap: var(--space-3);
    align-items: center;
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
    margin-top: var(--space-1);
  }

  @media (max-width: 639px) {
    .buttons button {
      flex: 1;
      height: 2.75rem;
    }
  }
</style>
