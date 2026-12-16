<script lang="ts">
import type {
  AboutView,
  CountryView,
  PlaceView,
} from "../../wasm/lexe_bot_wasm.js";
import { countries, zoneView } from "../lib/client";
import { now } from "../lib/clock.svelte";
import { LOCAL_TZ } from "../lib/format";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import {
  ABOUT_TITLE,
  agentChanged,
  city,
  nameCount,
  oneLine,
  zoneClock,
} from "./about";

/**
 * What the user set about themselves, which every home's agent goes by: a
 * name, saved as the user leaves its field or presses Enter, and a time
 * zone, picked by country, then, where its clocks differ, by place, and
 * saved as it is picked.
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

/** The country picked, while none of its places is. */
let picked = $state.raw<CountryView | null>(null);
/** The place picked last, which its zone alone may not tell: Texas. */
let place = $state.raw<PlaceView | null>(null);
const view = $derived(about.tz === null ? null : zoneView(about.tz));
const country = $derived(
  picked ?? countries.find(({ code }) => code === view?.country),
);
/** The country's places, if its clocks differ. */
const several = $derived(
  country?.zones.kind === "several" ? country.zones : null,
);
const entries = $derived(several ? [...several.common, ...several.places] : []);
/** The place shown: none while the country's is unanswered. */
const shown = $derived.by(() => {
  if (picked || !view) return "";
  return place?.zone === about.tz ? place.name : view.place;
});
const clock = $derived(
  about.tz !== null && !picked
    ? zoneClock(view?.name ?? about.tz, about.tz, now())
    : null,
);

function pickCountry(code: string) {
  const chosen = countries.find((entry) => entry.code === code);
  if (!chosen) return;
  place = null;
  if (chosen.zones.kind === "one") {
    setTz(chosen.zones.zone);
  } else {
    picked = chosen;
    saved = null;
  }
}

function pickPlace(name: string) {
  const chosen = entries.find((entry) => entry.name === name);
  if (!chosen) return;
  place = chosen;
  setTz(chosen.zone);
}

function setTz(tz: string | null) {
  picked = null;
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
      <div class="zone">
        <label class="field">
          <span class="label">Country</span>
          <select
            value={country?.code ?? ""}
            onchange={(e) => pickCountry(e.currentTarget.value)}
          >
            <!-- A zone of no country, as it is. -->
            {#if !country}<option value="">{about.tz}</option>{/if}
            {#each countries as { code, name } (code)}
              <option value={code}>{name}</option>
            {/each}
          </select>
        </label>
        {#if several}
          <label class="field">
            <span class="label">{several.label}</span>
            <select
              value={shown}
              onchange={(e) => pickPlace(e.currentTarget.value)}
            >
              {#if !shown}
                <option value="" disabled>Choose one</option>
              {:else if !entries.some(({ name }) => name === shown)}
                <option>{shown}</option>
              {/if}
              {#if several.common.length}
                <optgroup label="By time zone">
                  {#each several.common as { name } (name)}
                    <option>{name}</option>
                  {/each}
                </optgroup>
                <optgroup label="By state">
                  {#each several.places as { name } (name)}
                    <option>{name}</option>
                  {/each}
                </optgroup>
              {:else}
                {#each several.places as { name } (name)}
                  <option>{name}</option>
                {/each}
              {/if}
            </select>
          </label>
        {/if}
      </div>
      {#if clock}<p class="hint">{clock}</p>{/if}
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

  /* Side by side, but on a phone. */
  .zone {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
    max-width: 32rem;
  }

  @media (max-width: 479px) {
    .zone {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  /* Under its choice's words, past the button. */
  .zone,
  .zone + .hint,
  .choice .done {
    margin-left: calc(1rem + var(--space-2));
  }

  @media (max-width: 639px) {
    .about {
      padding: var(--space-5) var(--space-4);
    }
  }
</style>
