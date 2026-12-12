<script lang="ts">
/**
 * A small spinning ring, in `currentColor`. It is hidden from screen readers,
 * so say what's loading in text beside it.
 */
let { size = 16 }: { size?: number } = $props();
</script>

<span class="spinner" style:--size="{size}px" aria-hidden="true"></span>

<style>
  .spinner {
    display: inline-block;
    flex: none;
    width: var(--size);
    height: var(--size);
    border: 2px solid currentColor;
    border-right-color: transparent;
    border-radius: 50%;
    opacity: 0.7;
    animation: spin 0.8s linear infinite;
  }
</style>
