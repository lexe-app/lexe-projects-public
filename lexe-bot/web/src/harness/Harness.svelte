<script lang="ts">
import { onMount } from "svelte";
import BlockView from "../chat/BlockView.svelte";
import VirtualList from "../chat/VirtualList.svelte";
import { applyBlocks, type BlockList, endsTurn } from "../lib/blocks";
import { generateBlocks, streamingReply } from "./generate";

/**
 * A chat of `?n=` generated blocks (5,000 by default) in the chat's list, and
 * a reply that streams into its end at a model's pace, to measure the list.
 * `window.harness` drives it and reads frame times, for a script over CDP.
 * Development only.
 */

const CHAT = "harness";
const count = Number(new URLSearchParams(location.search).get("n") ?? 5000);

let list = $state.raw<BlockList>({ chat: CHAT, items: generateBlocks(count) });
let atEnd = $state(true);
let streaming = $state(false);
let timer: ReturnType<typeof setInterval> | undefined;
let replies = 0;

/** Adds a user message and a reply that streams in, a piece per 30 ms. */
function stream() {
  stop();
  replies++;
  const key = `stream-${replies}`;
  const user = {
    key: `${key}-user`,
    at: Date.now(),
    content: {
      kind: "user" as const,
      node: `${key}-user`,
      text: "Write me something long",
      shown: [{ kind: "paragraph" as const, inlines: [{ kind: "text" as const, text: "Write me something long" }] }],
      attachments: [],
      mine: true,
      routine: null,
      continues: false,
      branches: null,
      cost: null,
    },
  };
  const next = streamingReply(key, replies);
  const keys = [...list.items.map((b) => b.key), user.key, key];
  const blocks = [user, next()];
  list = applyBlocks(list, { kind: "blocks", chat: CHAT, keys, blocks });
  streaming = true;
  timer = setInterval(() => {
    list = applyBlocks(list, {
      kind: "blocks",
      chat: CHAT,
      keys: null,
      blocks: [next()],
    });
  }, 30);
}

function stop() {
  clearInterval(timer);
  streaming = false;
}

// --- Measuring --- //

let frames: number[] = [];
let recording = false;

function record(last: number) {
  if (!recording) return;
  requestAnimationFrame((now) => {
    frames.push(now - last);
    record(now);
  });
}

function percentile(sorted: number[], p: number): number {
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))];
}

const scroller = () => document.querySelector<HTMLElement>(".scroller")!;

onMount(() => {
  const harness = {
    stream,
    stop,
    /** Starts recording frame times. */
    startFrames() {
      frames = [];
      recording = true;
      requestAnimationFrame(record);
    },
    /** Stops recording, and gives the frame times' summary in ms. */
    stopFrames() {
      recording = false;
      const sorted = [...frames].sort((a, b) => a - b);
      return {
        frames: frames.length,
        p50: percentile(sorted, 0.5),
        p95: percentile(sorted, 0.95),
        p99: percentile(sorted, 0.99),
        max: sorted[sorted.length - 1],
        over33: frames.filter((f) => f > 33.4).length,
      };
    },
    distanceFromEnd() {
      const s = scroller();
      return s.scrollHeight - s.scrollTop - s.clientHeight;
    },
    /** The first row in view, and how far its top is from the viewport's. */
    firstVisible() {
      const s = scroller();
      const top = s.getBoundingClientRect().top;
      for (const row of s.querySelectorAll<HTMLElement>("[data-index]")) {
        const rect = row.getBoundingClientRect();
        if (rect.bottom > top) {
          return { index: Number(row.dataset.index), offset: rect.top - top };
        }
      }
      return null;
    },
    rendered: () => scroller().querySelectorAll("[data-index]").length,
    count: () => list.items.length,
  };
  Object.assign(window, { harness });
  return stop;
});
</script>

<div class="harness">
  <header>
    <strong>List harness</strong>
    <span class="muted small">{list.items.length.toLocaleString()} blocks</span>
    <span class="muted small">{atEnd ? "following" : "scrolled up"}</span>
    <button
      type="button"
      class="sm"
      onclick={() => (streaming ? stop() : stream())}
    >
      {streaming ? "Stop" : "Stream a reply"}
    </button>
  </header>
  <div class="list">
    <VirtualList
      items={list.items}
      key={(block) => block.key}
      label="Messages"
      bind:atEnd
    >
      {#snippet row(block, index)}
        <BlockView
          {block}
          chat={CHAT}
          running={streaming}
          endsTurn={endsTurn(list.items, index)}
          effectsAfter={() => []}
          effectsAfterMessage={() => []}
        />
      {/snippet}
    </VirtualList>
  </div>
</div>

<style>
  .harness {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  header {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--border);
  }

  header button {
    margin-left: auto;
  }

  .list {
    flex: 1;
    min-height: 0;
  }
</style>
