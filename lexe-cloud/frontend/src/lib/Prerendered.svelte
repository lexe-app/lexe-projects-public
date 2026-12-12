<script lang="ts">
import type { Component } from "svelte";
import Shell from "./Shell.svelte";

/** A page as the app first renders it, for prerendering at build time. */
let { page: Page }: { page: Component } = $props();
</script>

<Shell>
  <Page />
</Shell>
