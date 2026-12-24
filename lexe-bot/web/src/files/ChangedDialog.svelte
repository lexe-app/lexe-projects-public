<script lang="ts" module>
import { mount, unmount } from "svelte";
import ChangedDialog from "./ChangedDialog.svelte";

type Answer = "keep" | "show" | "replace";
/** What became of the file since it was opened. */
type Kind = "changed" | "gone";

/** Takes the question that is open back, unanswered. */
let withdraw = () => {};

/**
 * Asks what to do about a save of `name`, `changed` or `gone` meanwhile.
 * Gives null if the question was taken back first.
 */
export function askChanged(name: string, kind: Kind): Promise<Answer | null> {
  return new Promise((resolve) => {
    let open = true;
    const answer = (answer: Answer | null) => {
      if (!open) return;
      open = false;
      unmount(dialog);
      resolve(answer);
    };
    const dialog = mount(ChangedDialog, {
      target: document.body,
      props: { name, kind, onclose: answer },
    });
    withdraw = () => answer(null);
  });
}

/** Closes the question, as the edit it is about has ended. */
export function withdrawChanged(): void {
  withdraw();
}
</script>

<script lang="ts">
import { onMount } from "svelte";

/**
 * What a save says of a file that changed or went since it was opened. As
 * `ConfirmDialog`, with a third answer. Escape and Back keep editing.
 */
let {
  name,
  kind,
  onclose,
}: {
  name: string;
  kind: Kind;
  onclose: (answer: Answer) => void;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let keep: HTMLButtonElement;

onMount(() => {
  dialog.showModal();
  keep.focus();
});
</script>

<svelte:window onpopstate={() => dialog.close()} />

<dialog
  bind:this={dialog}
  class={{ gone: kind === "gone" }}
  aria-labelledby="{id}-title"
  aria-describedby="{id}-body"
  onclose={() => onclose((dialog.returnValue || "keep") as Answer)}
>
  {#if kind === "changed"}
    <h2 id="{id}-title">{name} changed since you opened it</h2>
    <p id="{id}-body">
      Your changes aren't saved yet. Replace the file with your text, or
      discard your changes and show the new version.
    </p>
  {:else}
    <h2 id="{id}-title">{name} no longer exists</h2>
    <p id="{id}-body">
      Your changes aren't saved yet. Save your text as a new file, or discard
      your changes.
    </p>
  {/if}
  <div class="buttons">
    <button
      bind:this={keep}
      type="button"
      class="ghost"
      onclick={() => dialog.close()}
    >
      Keep editing
    </button>
    <button
      type="button"
      class="secondary"
      onclick={() => dialog.close("show")}
    >
      Discard changes
    </button>
    <button
      type="button"
      class={kind === "changed" ? "danger" : ""}
      onclick={() => dialog.close("replace")}
    >
      {kind === "changed" ? "Replace file" : "Save as new file"}
    </button>
  </div>
</dialog>

<style>
  dialog {
    padding: var(--space-6);
  }

  /* As wide as its longer buttons need. */
  .gone {
    width: min(32rem, calc(100vw - 2rem));
  }

  p {
    margin: 0;
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
    margin-top: var(--space-6);
  }

  @media (max-width: 639px) {
    .buttons {
      flex-direction: column-reverse;
    }

    .buttons button {
      height: 2.75rem;
    }
  }
</style>
