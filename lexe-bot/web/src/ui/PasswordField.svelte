<script lang="ts">
import { tick } from "svelte";
import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import Icon from "./Icon.svelte";

/**
 * A password's field, with a button that shows it, and under it its error,
 * else the verdict on a new password as it is typed, else its hint.
 */
let {
  label,
  value = $bindable(""),
  autocomplete,
  error = "",
  verdict,
  hint = "",
  focus = false,
  disabled = false,
}: {
  label: string;
  value?: string;
  autocomplete: "current-password" | "new-password";
  error?: string;
  /** For a new password: why it is too weak, or null if it will do. */
  verdict?: ErrorView | null;
  hint?: string;
  /** Focuses it once it shows. */
  focus?: boolean;
  disabled?: boolean;
} = $props();

const id = $props.id();
let shown = $state(false);

/**
 * Focuses `input` once the page has updated. A dialog over the page may
 * close in the same update, as on a lock, and until then the page is inert.
 */
function focusSoon(input: HTMLInputElement) {
  void tick().then(() => input.focus());
}
</script>

<div class="field">
  <label for={id}>{label}</label>
  <div class="control">
    <input
      {id}
      type={shown ? "text" : "password"}
      {autocomplete}
      autocapitalize="none"
      spellcheck="false"
      aria-invalid={!!error}
      aria-describedby="{id}-note"
      {disabled}
      {@attach focus && focusSoon}
      bind:value
    />
    <button
      type="button"
      class="ghost icon sm"
      aria-label={shown ? "Hide password" : "Show password"}
      aria-pressed={shown}
      {disabled}
      onclick={() => (shown = !shown)}
    >
      <Icon name={shown ? "eye-off" : "eye"} size={16} />
    </button>
  </div>
  {#if error}
    <p class="error-text" id="{id}-note">{error}</p>
  {:else if verdict && value}
    <p class="verdict weak" id="{id}-note">{verdict.message}</p>
  {:else if verdict === null && value}
    <p class="verdict strong" id="{id}-note">
      <Icon name="check" size={14} stroke={2.5} /> Strong password
    </p>
  {:else if hint}
    <p class="hint" id="{id}-note">{hint}</p>
  {/if}
</div>

<style>
  .control {
    position: relative;
  }

  .verdict {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    font-size: var(--fs-xs);
  }

  .weak {
    color: var(--warn-text);
  }

  .strong {
    color: var(--ok-text);
  }

  input {
    padding-right: 2.75rem;
  }

  button {
    position: absolute;
    top: 50%;
    right: var(--space-1);
    color: var(--text-muted);
    transform: translateY(-50%);
  }

  button:hover {
    color: var(--text-strong);
  }
</style>
