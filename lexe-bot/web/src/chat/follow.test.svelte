<script lang="ts">
import VirtualList from "./VirtualList.svelte";

/** The chat's list of rows laid out at their `height`, for follow.test.ts. */
let { items }: { items: { key: string; height: number }[] } = $props();
</script>

<VirtualList {items} key={(item) => item.key} label="Messages">
  {#snippet row(item)}
    <div data-height={item.height}>{item.key}</div>
  {/snippet}
</VirtualList>
