<script lang="ts">
import Icon from "../ui/Icon.svelte";
import { leaveDetail } from "./places";

/** Returns to the opener in Settings or to the overview on a direct visit. */
let {
  href = "/settings",
}: {
  href?: string;
} = $props();
</script>

<a {href} onclick={(e) => leaveDetail(e, href)}>
  <Icon name="chevron-left" size={16} /> Settings
</a>

<style>
  a {
    display: inline-flex;
    min-height: 2.75rem;
    align-items: center;
    gap: var(--space-1);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-decoration: none;
  }

  a:hover {
    color: var(--text-strong);
    text-decoration: underline;
  }
</style>
