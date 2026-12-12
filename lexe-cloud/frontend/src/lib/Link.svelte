<script lang="ts">
import type { HTMLAnchorAttributes } from "svelte/elements";
import { navigate } from "./router.svelte";

/** An in-app link that navigates without a page load. */
let { href, children, ...rest }: HTMLAnchorAttributes & { href: string } =
  $props();

function handleClick(e: MouseEvent) {
  // Leave modified clicks (new tab, etc.) to the browser.
  if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) {
    return;
  }
  e.preventDefault();
  navigate(href);
}
</script>

<a {href} onclick={handleClick} {...rest}>{@render children?.()}</a>
