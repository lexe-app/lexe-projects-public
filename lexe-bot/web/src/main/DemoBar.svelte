<script lang="ts">
import { demoStoryPath } from "../lib/demo";
import { controlDemo, views } from "../lib/views.svelte";
import DemoSignUp from "./DemoSignUp.svelte";

let { inDesktop = false }: { inDesktop?: boolean } = $props();

const playback = $derived(views.demoPlayback);
const chat = $derived(playback?.chats[playback.index]);
const phase = $derived(playback?.phase);
const canToggle = $derived(phase === "playing" || phase === "paused");
const hasNext = $derived(!!playback?.chats[playback.index + 1]);

function toggle(e: MouseEvent & { currentTarget: HTMLButtonElement }) {
  const { dataset, value } = e.currentTarget;
  if (dataset.chat && (value === "pause" || value === "resume")) {
    controlDemo(dataset.chat, value);
  }
}
</script>

<section class="bar" class:in-desktop={inDesktop} aria-label="Demo playback">
  <p>Demo. The account and its data are made up.</p>
  <div class="actions">
    {#if chat && playback}
      {#if canToggle}
        <button
          type="button"
          class="secondary sm"
          data-chat={chat}
          value={phase === "paused" ? "resume" : "pause"}
          onclick={toggle}
        >
          {phase === "paused" ? "Resume" : "Pause"}
        </button>
      {/if}
      {#if hasNext && (canToggle || phase === "ended")}
        <button
          type="button"
          class="secondary sm"
          value={chat}
          onclick={(e) => controlDemo(e.currentTarget.value, "next")}
        >
          Next
        </button>
      {:else if phase === "ended"}
        <a class="button secondary sm" href={demoStoryPath(playback.index)}>
          Replay
        </a>
      {/if}
    {/if}
    <DemoSignUp />
  </div>
</section>

<style>
  .bar {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    align-items: center;
    padding: var(--space-1) var(--gutter);
    padding-top: calc(var(--space-1) + env(safe-area-inset-top));
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  @media (min-width: 640px) {
    .bar.in-desktop {
      padding-top: var(--space-1);
    }
  }

  p {
    flex: 1 1 11rem;
    min-width: 0;
  }

  .actions {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    justify-content: flex-end;
    max-width: 100%;
    margin-inline-start: auto;
  }
</style>
