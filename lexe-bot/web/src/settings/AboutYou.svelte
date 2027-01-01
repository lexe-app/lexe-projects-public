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
import Select from "../ui/Select.svelte";
import type { Option } from "../ui/select";
import {
  agentChanged,
  city,
  nameCount,
  oneLine,
  zoneClock,
} from "./about";
import OptionList from "./OptionList.svelte";

/**
 * What the user set about themselves, which every home's agent goes by: a
 * name, saved as the user leaves its field or presses Enter, and a time
 * zone, picked by country, then, where its clocks differ, by place, and
 * saved as it is picked.
 */
let {
  about,
  field,
}: {
  about: AboutView;
  field: "name" | "time_zone";
} = $props();

const id = $props.id();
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
    field !== "time_zone" && agentChanged("name", about.name_changed),
    field !== "name" && agentChanged("time zone", about.tz_changed),
  ].filter((line) => !!line),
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
/** The countries, under a zone of no country, as it is, while that is kept. */
const countryOptions = $derived.by(() => {
  const all = countries.map(({ code, name }) => ({ value: code, name }));
  return country ? all : [{ value: "", name: about.tz ?? "" }, ...all];
});
/** The country's places, under the one shown where they leave it out. */
const placeOptions = $derived.by(() => {
  const options = (places: PlaceView[], group?: string): Option<string>[] =>
    places.map(({ name }) => ({ value: name, name, group }));
  const all = several?.common.length
    ? [
        ...options(several.common, "By time zone"),
        ...options(several.places, "By state"),
      ]
    : options(several?.places ?? []);
  const listed = !shown || entries.some(({ name }) => name === shown);
  return listed ? all : [{ value: shown, name: shown }, ...all];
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

<div class="about">
  {#if field === "name"}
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
  {:else}
  <fieldset class="choice">
    <legend>Time zone</legend>
    <OptionList
      name="tz"
      options={[
        ["device", `Same as my device (${city(LOCAL_TZ)} now)`],
        ["chosen", "A time zone I choose"],
      ]}
      value={about.tz === null ? "device" : "chosen"}
      onpick={(zone) => setTz(zone === "device" ? null : LOCAL_TZ)}
    />
    {#if about.tz !== null}
      <div class="zone">
        <div class="field">
          <label for="{id}-country">Country</label>
          <Select
            id="{id}-country"
            label="Country"
            value={country?.code ?? ""}
            options={countryOptions}
            onpick={pickCountry}
          />
        </div>
        {#if several}
          <div class="field">
            <label for="{id}-place">{several.label}</label>
            <Select
              id="{id}-place"
              label={several.label}
              value={shown}
              options={placeOptions}
              placeholder="Choose one"
              onpick={pickPlace}
            />
          </div>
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
  {/if}
  {#if changed.length}
    <div class="changed">
      {#each changed as line (line)}<p class="hint">{line}</p>{/each}
    </div>
  {/if}
</div>

<style>
  .about {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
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
    margin-top: calc(-1 * var(--space-2));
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

  /* Side by side, but on a phone. */
  .zone {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
    max-width: 32rem;
    /* With the fieldset's gap, --space-4 under the box. */
    margin-top: var(--space-2);
  }

  @media (max-width: 479px) {
    .zone {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
