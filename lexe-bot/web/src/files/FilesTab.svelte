<script lang="ts">
import {
  type FilesPlace,
  guardLeaving,
  placePath,
} from "../lib/router.svelte";
import { guardTab, tabMayGo } from "../main/tabs.svelte";
import FilesBrowser from "./FilesBrowser.svelte";

/**
 * The file browser in a tab beside a chat, at `place`, which each of its
 * moves changes: no address or history step of its own.
 */
let {
  place,
  onmove,
}: {
  place: FilesPlace;
  /** Moves it to `place`. */
  onmove: (place: FilesPlace) => void;
} = $props();

/**
 * Has `question` asked before it moves, before its tab goes, and before the
 * address leaves its chat, until unset.
 */
function guard(question: (() => Promise<boolean>) | null) {
  guardTab(question);
  guardLeaving(question);
}

/** Moves it to `to`, once an edit in it may go. */
async function go(to: FilesPlace) {
  if (await tabMayGo()) onmove(to);
}
</script>

<FilesBrowser
  {place}
  {go}
  href={placePath}
  guardLeaving={guard}
  headingLevel={2}
  pickHome={false}
/>
