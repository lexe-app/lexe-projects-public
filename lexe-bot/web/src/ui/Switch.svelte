<script lang="ts">
/**
 * An on/off switch, as lexe.cloud's frontend draws it: a checkbox with the
 * `switch` role, a track and a thumb, filled as lexe.bot's checkboxes are.
 * It shows `checked` alone: a click asks `onchange` for the change, which
 * shows once `checked` follows.
 */
let {
  checked,
  id,
  disabled = false,
  busy = false,
  describedby,
  onchange,
}: {
  checked: boolean;
  /** The id a `<label>` names it by. */
  id: string;
  disabled?: boolean;
  /** While its change is under way, when it looks off but keeps focus. */
  busy?: boolean;
  describedby?: string;
  onchange: (on: boolean) => void;
} = $props();
</script>

<input
  {id}
  type="checkbox"
  role="switch"
  class="switch"
  aria-checked={checked}
  aria-describedby={describedby}
  {checked}
  {disabled}
  aria-disabled={busy || undefined}
  onchange={(e) => {
    const on = e.currentTarget.checked;
    e.currentTarget.checked = checked;
    if (!busy) onchange(on);
  }}
/>

<style>
  .switch {
    position: relative;
    flex: none;
    width: 2.25rem;
    min-height: 0;
    height: 1.25rem;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-pill);
    background: var(--surface-2);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease);
    appearance: none;
  }

  /* Off, a grey thumb; on, the track filled and the thumb the page's. */
  .switch::before {
    position: absolute;
    top: 1px;
    left: 1px;
    width: calc(1.25rem - 4px);
    height: calc(1.25rem - 4px);
    border-radius: 50%;
    background: var(--text-muted);
    content: "";
    transition:
      transform var(--dur-fast) var(--ease),
      background var(--dur-fast) var(--ease);
  }

  .switch:checked {
    border-color: var(--text-strong);
    background: var(--text-strong);
  }

  .switch:checked::before {
    background: var(--surface);
    transform: translateX(1rem);
  }

  .switch:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
    border-color: var(--border-strong);
  }

  .switch:checked:focus-visible {
    border-color: var(--text-strong);
  }

  .switch:disabled,
  .switch[aria-disabled="true"] {
    cursor: not-allowed;
    opacity: 0.5;
  }
</style>
