<script lang="ts">
/**
 * An account number, shown grouped as the core gives it (`1234 567 894`).
 * The groups are spaced by CSS, not by spaces, so selecting and copying it
 * gives the bare digits, and a screen reader reads one number.
 */
let { number }: { number: string } = $props();

const groups = $derived(number.trim().split(/\s+/));
</script>

<span class="account-number"
  >{#each groups as group, i (i)}<span>{group}</span>{/each}</span
>

<style>
  .account-number > span + span {
    margin-left: 1ch;
  }
</style>
