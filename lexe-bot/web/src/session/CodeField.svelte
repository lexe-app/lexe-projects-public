<script module lang="ts">
/** The `notice` once a new code was asked for. */
export const RESENT = "A new code is on its way.";
</script>

<script lang="ts">
import Icon from "../ui/Icon.svelte";

/**
 * The field for a code mailed to the user, which takes the cursor as it
 * shows: under it, why the last code was refused, else `notice`, else that
 * the core takes it as typed.
 */
let {
  value = $bindable(""),
  error = "",
  notice = "",
  disabled = false,
}: {
  value?: string;
  error?: string;
  /** Good news of the code, such as that a new one was sent. */
  notice?: string;
  disabled?: boolean;
} = $props();

const id = $props.id();
</script>

<div class="field">
  <label for={id}>Code</label>
  <input
    {id}
    class="mono"
    autocomplete="one-time-code"
    inputmode="text"
    autocapitalize="characters"
    autocorrect="off"
    spellcheck="false"
    {disabled}
    aria-invalid={!!error}
    aria-describedby="{id}-note"
    {@attach (input) => input.focus()}
    bind:value
  />
  {#if error}
    <p class="error-text" id="{id}-note">{error}</p>
  {:else if notice}
    <p class="notice" id="{id}-note">
      <Icon name="check" size={14} stroke={2.5} />
      {notice}
    </p>
  {:else}
    <p class="hint" id="{id}-note">Spaces, dashes and case don't matter.</p>
  {/if}
</div>

<style>
  .notice {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    color: var(--ok-text);
    font-size: var(--fs-xs);
  }
</style>
