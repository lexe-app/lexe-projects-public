<script lang="ts">
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { updateLine } from "../connections/connectors";
import { openDesktopView } from "../desktop/open";
import { dispatch, views } from "../lib/views.svelte";
import HaltNotice from "../main/HaltNotice.svelte";
import {
  computerDeleted,
  diskRow,
  headLine,
  homeIcon,
  homeStatus,
  newComputer,
  removing,
} from "../main/homes";
import PairForm from "../main/PairForm.svelte";
import UpdateNotice from "../main/UpdateNotice.svelte";
import Icon from "../ui/Icon.svelte";
import HomeSecrets from "./HomeSecrets.svelte";
import { enterDetail } from "./places";
import RemoveHome from "./RemoveHome.svelte";
import { sandboxLine } from "./sandbox";
import { homeTitle } from "./sections";

/** A Settings detail for a home's status, storage, and controls. */
let {
  home,
  onremoval,
  updateHelp = false,
}: {
  home: HomeView;
  /** Gets the home when its removal is sent, and null when the dialog closes. */
  onremoval: (home: HomeView | null) => void;
  /** Show update instructions for a warning without an update offer. */
  updateHelp?: boolean;
} = $props();

let removal = $state(false);
const status = $derived(homeStatus(home, views.credits));
const cloud = $derived(home.kind === "cloud");
const sandbox = $derived(sandboxLine(home));
const computer = $derived(computerDeleted(home) ?? newComputer(home));
</script>

<div class="home">
  <div class="home-head">
    <Icon name={homeIcon(home)} size={20} />
    <div class="home-text">
      <h3 id={homeTitle(home)} tabindex="-1">{home.name}</h3>
      <p class="muted small">{headLine(home, views.credits)}</p>
    </div>
    <span class={["pill", status.tone]}>{status.label}</span>
  </div>
  {#if sandbox}
    <p class="hint sandbox" id={`sandbox-${home.id}`} tabindex="-1">{sandbox}</p>
  {/if}
  {#if computer}
    <p class="hint sandbox">{computer}</p>
  {/if}
  {#if home.state.kind === "halted"}
    <div class="halt">
      <HaltNotice home={home.id} halt={home.state.halt} />
    </div>
  {/if}
  {#if home.update}
    <div class="update" id={`update-${home.id}`} tabindex="-1">
      <UpdateNotice home={home.id} update={home.update} />
    </div>
  {/if}
  {#if updateHelp && !home.update}
    <p class="hint" id={`update-${home.id}`} tabindex="-1">
      {updateLine(home) ?? "Update lexebot on this computer to connect services."}
    </p>
  {/if}
  <div class="home-actions">
    <label class="radio">
      <input
        type="radio"
        name="selected-home"
        checked={home.selected}
        onchange={() => dispatch({ kind: "select_home", home: home.id })}
      />
      New chats go here
    </label>
    <div class="buttons">
      {#if status.action?.kind === "wake"}
        <button
          type="button"
          class="secondary sm"
          onclick={(e) => {
            dispatch({ kind: "wake", home: home.id });
            e.currentTarget.closest(".home")?.querySelector("input")?.focus();
          }}
        >
          {status.action.label}
        </button>
      {:else if status.action?.kind === "credits"}
        <a
          class="button secondary sm"
          href="/credits"
          id="home-credits"
          onclick={(e) => enterDetail(e, "/credits", "home-credits")}
        >
          See your credit
        </a>
      {/if}
      {#if cloud}
        <button
          type="button"
          class="secondary sm"
          onclick={(e) => void openDesktopView(home.id, e.currentTarget)}
        >
          <Icon name="monitor" size={14} /> Desktop
        </button>
      {/if}
      {#if home.deletion && !removing(home)}
        <button
          type="button"
          class="ghost sm end"
          onclick={() => (removal = true)}
        >
          Remove this home
        </button>
      {/if}
    </div>
  </div>
  {#if home.state.kind === "unpaired"}
    <PairForm {home} />
  {/if}
  {#if home.disk}
    {@const disk = home.disk}
    {@const row = diskRow(home)}
    <div class="part">
      <div class="disk" id={row} tabindex="-1">
        <div class="usage">
          <h4 id="{row}-label">{disk.label}</h4>
          <span>{disk.usage}</span>
        </div>
        <div
          class={["meter", disk.warning && "warn"]}
          role="progressbar"
          aria-labelledby="{row}-label"
          aria-valuemin={0}
          aria-valuemax={1}
          aria-valuenow={disk.fraction}
          aria-valuetext={disk.usage}
        >
          <span style:width="{disk.fraction * 100}%"></span>
        </div>
        {#if disk.warning}
          <div class="callout warn" role="note">
            <Icon name="alert" size={16} />
            <div>
              <p class="title">{disk.warning.title}</p>
              <p>{disk.warning.body}</p>
            </div>
          </div>
        {/if}
      </div>
    </div>
  {/if}
  {#if !removing(home)}
    <div class="part">
      <HomeSecrets {home} />
    </div>
  {/if}
</div>

{#if removal && home.deletion}
  <RemoveHome
    {home}
    deletion={home.deletion}
    onremove={() => onremoval(home)}
    onclose={() => {
      removal = false;
      onremoval(null);
    }}
  />
{/if}

<style>
  .home-head {
    display: flex;
    gap: var(--space-3);
    align-items: flex-start;
  }

  .home-head > :global(svg) {
    margin-top: 0.15rem;
    color: var(--text-muted);
  }

  .home-text {
    flex: 1;
    min-width: 0;
  }

  .sandbox,
  .halt,
  .update {
    margin-left: calc(20px + var(--space-3));
  }

  .home-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
    justify-content: space-between;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .disk {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .disk:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: var(--space-1);
  }

  .usage {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    align-items: baseline;
    justify-content: space-between;
    color: var(--text);
    font-size: var(--fs-sm);
  }

  .disk .title {
    color: var(--text-strong);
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

  .home {
    display: grid;
    gap: var(--space-3);
  }

  .part {
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
  }
</style>
