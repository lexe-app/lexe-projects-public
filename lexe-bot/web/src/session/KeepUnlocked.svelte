<script lang="ts">
/**
 * This browser's choice to keep the account unlocked across reloads, which
 * the core keeps where a browser leaves it to the user.
 */
let {
  keep = $bindable(),
  hint = "Untick this box on a device that isn't yours.",
}: {
  keep: boolean;
  /** What the choice means, under its words. */
  hint?: string;
} = $props();
</script>

<label class="check">
  <input type="checkbox" bind:checked={keep} />
  <span>
    Keep this browser unlocked
    <span class="hint">{hint}</span>
  </span>
</label>

<style>
  .check .hint {
    display: block;
    font-weight: 400;
  }
</style>
