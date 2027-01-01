<script lang="ts">
import type { Snippet } from "svelte";

/** A title over some of a `PickMenu`'s choices, each a `PickRow`. */
let { title, children }: { title: string; children: Snippet } = $props();
</script>

<fieldset>
  <legend>{title}</legend>
  {@render children()}
</fieldset>

<style>
  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: var(--space-2) var(--space-3) var(--space-1);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }
</style>
