<script lang="ts">
import type { AboutView } from "../../wasm/lexe_bot_wasm.js";
import { LOCAL_TZ } from "../lib/format";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import {
  ABOUT_TITLE,
  agentChanged,
  city,
  nameCount,
  oneLine,
  REGIONS,
  ZONES,
} from "./about";

/**
 * What the user set about themselves, which every home's agent goes by: a
 * name, saved as the user leaves its field or presses Enter, and a time
 * zone, saved as it is picked.
 */
let { about }: { about: AboutView } = $props();

const kept = $derived(about.name ?? "");
/** The user's name, while it differs from what is kept. */
let draft = $state<string | null>(null);
const count = $derived(nameCount(draft ?? kept, about.max_name_chars));
/** What the user saved last, until they change something else. */
let saved = $state<"name" | "tz" | null>(null);
/**
 * The name saved since the user last typed, so that Enter, then leaving the
 * field, saves it once.
 */
let sent: string | null = null;
const changed = $derived(
  [
    agentChanged("name", about.name_changed),
    agentChanged("time zone", about.tz_changed),
  ].filter((line) => line !== null),
);

// Edits that come to what is kept are no edits, as once a save is kept.
$effect(() => {
  if (draft === kept) draft = null;
});

function edit(name: string) {
  saved = null;
  sent = null;
  draft = name;
}

function saveName() {
  if (draft === null || count?.over) return;
  const name = oneLine(draft);
  draft = name;
  if (name === kept || name === sent) return;
  sent = name;
  saved = "name";
  dispatch({ kind: "set_about", field: { kind: "name", name } });
}

function setTz(tz: string | null) {
  saved = "tz";
  dispatch({ kind: "set_about", field: { kind: "tz", tz } });
}
</script>

<section class="about" aria-labelledby={ABOUT_TITLE}>
  <h2 id={ABOUT_TITLE} tabindex="-1">About you</h2>
  <p class="muted small">
    Your agent goes by these in every chat. You can also tell it to change
    them.
  </p>
  <div class="name">
    <label class="field">
      <span class="label">Name</span>
      <input
        type="text"
        autocomplete="name"
        placeholder="What should your agent call you?"
        aria-invalid={count?.over}
        value={draft ?? kept}
        oninput={(e) => edit(e.currentTarget.value)}
        onblur={saveName}
        onkeydown={(e) => {
          if (e.key === "Enter") saveName();
        }}
      />
    </label>
    {#if count}
      <p class={["hint", "count", count.over && "over"]}>{count.line}</p>
    {/if}
    {#if saved === "name" && about.name_changed?.by === "user"}
      <p class="done" role="status">
        <Icon name="check" size={16} /> Name saved
      </p>
    {/if}
  </div>
  <fieldset class="choice">
    <legend>Time zone</legend>
    <label class="radio">
      <input
        type="radio"
        name="tz"
        checked={about.tz === null}
        onchange={() => setTz(null)}
      />
      Same as my device ({city(LOCAL_TZ)} now)
    </label>
    <label class="radio">
      <input
        type="radio"
        name="tz"
        checked={about.tz !== null}
        onchange={() => setTz(LOCAL_TZ)}
      />
      One I choose
    </label>
    {#if about.tz !== null}
      <select
        aria-label="Time zone"
        value={about.tz}
        onchange={(e) => setTz(e.currentTarget.value)}
      >
        <!-- A zone this browser doesn't know, by its name. -->
        {#if !ZONES.includes(about.tz)}
          <option value={about.tz}>{about.tz}</option>
        {/if}
        {#each REGIONS as [region, zones] (region)}
          <optgroup label={region}>
            {#each zones as zone (zone)}
              <option value={zone}>{city(zone)}</option>
            {/each}
          </optgroup>
        {/each}
      </select>
    {/if}
    {#if saved === "tz" && about.tz_changed?.by === "user"}
      <p class="done" role="status">
        <Icon name="check" size={16} /> Time zone saved
      </p>
    {/if}
  </fieldset>
  {#if changed.length}
    <div class="changed">
      {#each changed as line (line)}<p class="hint">{line}</p>{/each}
    </div>
  {/if}
</section>

<style>
  .about {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-6);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  .name {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    max-width: 24rem;
  }

  .count {
    font-variant-numeric: tabular-nums;
  }

  .changed {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .count.over {
    color: var(--bad);
  }

  .done {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    color: var(--ok-text);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .choice {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: 0;
  }

  .choice legend {
    margin-bottom: var(--space-2);
    padding: 0;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .radio {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text);
    font-size: var(--fs-sm);
    cursor: pointer;
  }

  .radio input {
    width: 1rem;
    height: 1rem;
    min-height: 0;
    margin: 0;
    accent-color: var(--text-strong);
  }

  /* Under its choice's words, past the button. */
  select {
    width: auto;
    max-width: calc(min(24rem, 100%) - 1rem - var(--space-2));
    margin-left: calc(1rem + var(--space-2));
  }

  /* As the select is, under its choice's words. */
  .choice .done {
    margin-left: calc(1rem + var(--space-2));
  }

  @media (max-width: 639px) {
    .about {
      padding: var(--space-5) var(--space-4);
    }
  }
</style>
