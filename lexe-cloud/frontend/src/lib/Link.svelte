<script lang="ts">
import type { HTMLAnchorAttributes } from "svelte/elements";
import { navigate, router } from "./router.svelte";

/**
 * An in-app link that navigates without a page load, except from the landing
 * page.
 */
let { href, children, ...rest }: HTMLAnchorAttributes & { href: string } =
  $props();

function handleClick(e: MouseEvent) {
  // Leave modified clicks (new tab, etc.) to the browser.
  if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) {
    return;
  }
  // The landing page may be served at another name than the app's, whose
  // server may send the app's pages on to the app's name: from it, load the
  // linked page, so that its request reaches that server. A link to the
  // landing page itself stays a no-op.
  if (router.path === "/" && href !== "/") {
    return;
  }
  e.preventDefault();
  navigate(href);
}
</script>

<a {href} onclick={handleClick} {...rest}>{@render children?.()}</a>
