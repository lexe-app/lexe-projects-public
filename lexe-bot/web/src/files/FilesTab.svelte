<script lang="ts">
import { untrack } from "svelte";
import {
  type FilesPlace,
  guardLeaving,
  placePath,
} from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { guardTab, tabMayGo } from "../main/tabs.svelte";
import FilesBrowser from "./FilesBrowser.svelte";
import { changesFiles } from "./files";

/**
 * The file browser in a tab beside chat `chat`, at `place`, which each of
 * its moves changes: no address or history step of its own. It lists its
 * folder again as each call that can change files ends in the chat.
 */
let {
  chat,
  place,
  onmove,
}: {
  chat: string;
  place: FilesPlace;
  /** Moves it to `place`. */
  onmove: (place: FilesPlace) => void;
} = $props();

let browser = $state<FilesBrowser>();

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

/**
 * The keys of the chat's ended calls that can change files; null while the
 * blocks held are another chat's.
 */
const ended = $derived(
  views.blocks.chat === chat
    ? views.blocks.items
        .filter(
          ({ content }) =>
            content.kind === "tool_call" &&
            changesFiles(content.name) &&
            (content.status === "done" || content.status === "failed"),
        )
        .map((block) => block.key)
    : null,
);

// Those that had ended as the tab showed are in the folder's first list.
let seen: Set<string> | undefined;
$effect(() => {
  if (!ended) return;
  const fresh = seen && ended.some((key) => !seen?.has(key));
  seen = new Set(ended);
  if (fresh) untrack(() => browser?.relistFolder());
});
</script>

<FilesBrowser
  bind:this={browser}
  {place}
  {go}
  href={placePath}
  guardLeaving={guard}
  headingLevel={2}
  pickHome={false}
/>
