<script lang="ts">
import type { PrivacyLevelView } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import { levelIcon, readers } from "./level";

/** The lock of who can read what is named beside it, at `level`. */
let { level }: { level: PrivacyLevelView } = $props();

const who = $derived(readers(level));
</script>

<span class="level" title="Who can read it: {who}">
  <Icon name={levelIcon(level)} size={14} />
  <span class="sr-only">(who can read it: {who.toLowerCase()})</span>
</span>

<style>
  /* In the colour of the text beside it. */
  .level {
    display: inline-flex;
    flex: none;
  }
</style>
