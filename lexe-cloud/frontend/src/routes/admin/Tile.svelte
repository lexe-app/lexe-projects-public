<script lang="ts">
/** A headline number. */
let {
  label,
  value,
  detail,
}: { label: string; value: string | number; detail?: string } = $props();
</script>

<div class="tile">
  <p class="tile-label">{label}</p>
  <p class="figure">{value}</p>
  {#if detail}<p class="muted small">{detail}</p>{/if}
</div>
