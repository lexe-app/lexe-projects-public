<script lang="ts">
import type { Snippet } from "svelte";
import {
  guardLeaving,
  navigate,
  placePath,
  type Route,
  router,
} from "../lib/router.svelte";
import FilesBrowser from "./FilesBrowser.svelte";

/**
 * The Files page: the file browser at the place the address names, each of
 * its moves a new entry in the history, which Back steps through.
 */
let {
  route,
  menuButton,
}: {
  route: Extract<Route, { page: "files" }>;
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
} = $props();

let browser = $state<FilesBrowser>();
</script>

<!-- A move through history focuses where it went, as a link does. A step
into or out of the viewer leaves the same file underneath. The viewer itself
restores focus. -->
<svelte:window
  onpopstate={() => {
    if (!router.lastViewer) browser?.focusHere();
  }}
/>

<FilesBrowser
  bind:this={browser}
  place={route}
  go={(place) => navigate(placePath(place))}
  href={placePath}
  {guardLeaving}
  back={router.back}
  {menuButton}
/>
