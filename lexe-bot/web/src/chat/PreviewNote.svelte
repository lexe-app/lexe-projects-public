<script lang="ts">
import type { PreviewNote } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";

/**
 * A note of an approval's preview, as whom the call emails: whole, if it fits
 * on one line or lists nothing, else what leads its list, then each entry on
 * a line of its own.
 */
let { note }: { note: PreviewNote } = $props();

/** Whether the whole note is wider than its box. */
let wraps = $state(false);

/**
 * Follows whether the whole note fits in `box`, as either changes size: the
 * box with the window, the note as a font loads. An observer is told before
 * the page is painted, so that the wrong form never shows.
 */
function follow(box: Element) {
  const line = box.querySelector(".line")!;
  const width = (e: Element) => e.getBoundingClientRect().width;
  const measure = () => {
    wraps = width(line) > width(box);
  };
  measure();
  const observer = new ResizeObserver(measure);
  observer.observe(box);
  observer.observe(line);
  return () => observer.disconnect();
}
</script>

<div class="callout notice" role="note">
  <Icon name="mail" size={16} />
  {#if note.list}
    <div class="box" {@attach follow}>
      <div class="ruler" aria-hidden="true">
        <span class="line" data-text={note.text}></span>
      </div>
      {#if wraps}
        <p>{note.list.lead}</p>
        <ul>
          {#each note.list.items as item}<li>{item}</li>{/each}
        </ul>
      {:else}
        <p>{note.text}</p>
      {/if}
    </div>
  {:else}
    <p>{note.text}</p>
  {/if}
</div>

<style>
  /* As wide as the callout leaves it, whichever form it holds. */
  .box {
    flex: 1;
    min-width: 0;
  }

  /* The whole note on one line, to measure: unseen, in no one's way, and
   * drawn by the style, so that it is neither read out nor found. */
  .ruler {
    width: 0;
    height: 0;
    overflow: hidden;
    visibility: hidden;
  }

  .line {
    display: inline-block;
    white-space: nowrap;
  }

  .line::before {
    content: attr(data-text);
  }

  ul {
    margin: 0;
    padding: 0 0 0 var(--space-4);
    list-style: none;
  }
</style>
