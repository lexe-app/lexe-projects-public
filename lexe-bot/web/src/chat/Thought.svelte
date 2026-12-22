<script lang="ts">
import { untrack } from "svelte";
import type { MdBlock } from "../../wasm/lexe_bot_wasm.js";
import Markdown from "./Markdown.svelte";
import type { FileLinks } from "./markdown";

/**
 * An opened thought, as a quiet aside that scrolls on its own once it is too
 * tall. While the agent still thinks, it follows the text's end, from its
 * opening and until the user scrolls up, as the chat follows its own.
 */
let {
  blocks,
  streaming,
  files,
  key,
}: {
  blocks: readonly MdBlock[];
  streaming: boolean;
  /** As `Markdown` takes it. */
  files?: FileLinks;
  /** The chat block's, as `Markdown` takes it. */
  key: string;
} = $props();

/** How near its text's end, in px, the box still follows it. */
const END_THRESHOLD = 32;

/** Whether the text goes on past each of the box's ends. */
let above = $state(false);
let below = $state(false);

/**
 * Keeps `box` at its text's end as the text grows, while it is there: from
 * the start if the agent still thinks.
 */
function follow(box: HTMLElement) {
  let stuck = untrack(() => streaming);
  let top = 0;

  const left = () => box.scrollHeight - box.scrollTop - box.clientHeight;
  const readEnds = () => {
    above = box.scrollTop > 1;
    below = left() > 1;
  };
  // The text may have grown since the scroll, which is reported a frame late,
  // so only a scroll up leaves the end.
  const onscroll = () => {
    const near = left() <= END_THRESHOLD;
    stuck = box.scrollTop < top ? near : stuck || near;
    top = box.scrollTop;
    readEnds();
  };
  const observer = new ResizeObserver(() => {
    if (stuck) {
      box.scrollTop = box.scrollHeight;
      top = box.scrollTop;
    }
    readEnds();
  });

  box.addEventListener("scroll", onscroll);
  observer.observe(box.firstElementChild!);
  return () => {
    box.removeEventListener("scroll", onscroll);
    observer.disconnect();
  };
}
</script>

<!-- Focusable, so that the keyboard can scroll it. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- biome-ignore lint/a11y/noNoninteractiveTabindex: as above. -->
<div class="thought" class:above class:below tabindex="0" {@attach follow}>
  <Markdown {blocks} {streaming} breaks {files} {key} />
</div>

<style>
  /* Scrollbars may show only while scrolling, so the text fades out at an end
   * that has more. */
  .thought {
    --above: 0rem;
    --below: 0rem;
    max-height: 20rem;
    padding-left: var(--space-4);
    overflow-y: auto;
    border-left: 2px solid var(--border);
    mask-image: linear-gradient(
      transparent,
      black var(--above),
      black calc(100% - var(--below)),
      transparent
    );
  }

  .above {
    --above: 2rem;
  }

  .below {
    --below: 2rem;
  }

  /* The mask would cut the focus ring off. */
  .thought:focus-visible {
    mask-image: none;
  }

  .thought :global(.md) {
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
</style>
