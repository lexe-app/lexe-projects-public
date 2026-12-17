<script lang="ts">
import { onMount } from "svelte";
import * as api from "../../lib/api";
import Credits from "../../lib/credits/Credits.svelte";
import { AWAKE_POLL_MS } from "../../lib/desktop/deadline";
import SleepNotice from "../../lib/desktop/SleepNotice.svelte";
import { wakeFailureText, wakingText } from "../../lib/desktop/wake";
import { date, grouped, short } from "../../lib/format";
import { loadRootSecret } from "../../lib/keys";
import Link from "../../lib/Link.svelte";
import Secret from "../../lib/Secret.svelte";
import { bearer, forget } from "../../lib/session.svelte";
import { site } from "../../lib/site.svelte";
import DeleteAccount from "./DeleteAccount.svelte";
import Email from "./Email.svelte";
import Unattended from "./Unattended.svelte";

/** The account, its desktop, and its credits. */
let { account }: { account: api.Account } = $props();

let desktop = $state<api.Desktop | null>();
let error = $state("");
let showSecret = $state(false);
let deleting = $state(false);

/** How often a waking or sleeping desktop is looked at again. */
const POLL_MS = 1000;

/** What the desktop's state tells the user: a label, and a sentence. */
function stateText(desktop: api.Desktop): [string, string] {
  switch (desktop.state) {
    case "coming_soon":
      return [
        "Coming soon",
        "Your desktop exists, but it can't be opened yet. It will open here, in your browser, once the browser can verify the host it runs on.",
      ];
    case "asleep":
      return [
        "Asleep",
        wakeFailureText(desktop) ??
          "Wake it to use it. Its disk keeps your files.",
      ];
    case "waking":
      return ["Waking", wakingText(desktop)];
    case "awake":
      return ["Awake", "It sleeps after a while unused."];
    case "sleeping":
      return [
        "Going to sleep",
        "Its host is closing it and detaching your disk.",
      ];
  }
}

onMount(async () => {
  try {
    desktop = await api.getDesktop(await bearer());
  } catch (e) {
    if (e instanceof api.ApiError && e.status === 404) desktop = null;
    else error = api.errorMessage(e);
  }
});

// A desktop on its way somewhere is looked at until it gets there.
$effect(() => {
  if (desktop?.state !== "waking" && desktop?.state !== "sleeping") return;
  const timer = setTimeout(async () => {
    try {
      desktop = await api.getDesktop(await bearer());
    } catch (e) {
      error = api.errorMessage(e);
    }
  }, POLL_MS);
  return () => clearTimeout(timer);
});

// An awake one now and then, for a deadline to sleep by, which a release
// since may have given it. A failed look leaves it as it was.
$effect(() => {
  if (desktop?.state !== "awake") return;
  const timer = setInterval(async () => {
    try {
      desktop = await api.getDesktop(await bearer());
    } catch (e) {
      console.warn("Desktop:", e);
    }
  }, AWAKE_POLL_MS);
  return () => clearInterval(timer);
});

async function wakeOrSleep(change: (token: string) => Promise<api.Desktop>) {
  error = "";
  try {
    desktop = await change(await bearer());
  } catch (e) {
    error = api.errorMessage(e, account);
  }
}

function forgetDevice() {
  const sure = confirm(
    "Forget the root secret on this device? Without your saved copy, the account and its desktop are gone for good.",
  );
  if (sure) forget();
}
</script>

<h1>Your desktop</h1>

<div class="cards">
  <article class="card">
    <h2>Desktop</h2>
    {#if desktop === undefined}
      <p class="muted" role="status">Loading…</p>
    {:else if desktop === null}
      <p>No desktop yet.</p>
    {:else}
      {@const [label, text] = stateText(desktop)}
      <p><span class={["pill", "status", desktop.state]}>{label}</span></p>
      <p>{text}</p>
      <SleepNotice sleepsAt={desktop.sleeps_at} />
      {#if account.sponsored_by}
        <p class="muted">Provided by {account.sponsored_by.name}.</p>
      {/if}
      {#if desktop.state !== "coming_soon" && desktop.state !== "sleeping"}
        <p><Link href="/app/desktop" class="button">Open your desktop</Link></p>
      {/if}
      <dl>
        <dt>Tier</dt>
        <dd class="capitalize">{desktop.tier}</dd>
        <dt>Instance</dt>
        <dd class="mono">{short(desktop.instance_id)}</dd>
        <dt>Host</dt>
        <dd>
          {#if desktop.placement}
            <span class="mono">{short(desktop.placement.host_id)}</span>, as
            container
            <span class="mono">{short(desktop.placement.tenant_id)}</span>
          {:else}
            None while asleep
          {/if}
        </dd>
      </dl>
      <div class="actions">
        {#if desktop.state === "asleep"}
          <button type="button" onclick={() => wakeOrSleep(api.wakeDesktop)}
            >Wake</button
          >
        {:else if desktop.state === "waking" || desktop.state === "awake"}
          <button
            type="button"
            class="secondary"
            onclick={() => wakeOrSleep(api.sleepDesktop)}>Sleep</button
          >
        {/if}
      </div>
    {/if}
  </article>

  <!-- A sponsor pays for its desktops, so there is nothing to top up. -->
  {#if !account.sponsored_by}
    <Credits />
  {/if}

  <!-- Only a sponsor wakes a desktop with nobody present. -->
  {#if account.sponsored_by && desktop}
    <Unattended {desktop} sponsor={account.sponsored_by} />
  {/if}

  <article class="card wide">
    <h2>Account</h2>
    <dl>
      <dt>Account pubkey</dt>
      <dd class="mono">{grouped(account.user_pk)}</dd>
      <!-- A server that takes no address still shows one kept from before. -->
      {#if site.takesEmail || account.email}
        <dt>Email</dt>
        <dd><Email {account} /></dd>
      {/if}
      <dt>Created</dt>
      <dd>{date(account.created_at)}</dd>
    </dl>
    <div class="actions">
      <button
        type="button"
        class="secondary"
        onclick={() => (showSecret = !showSecret)}
        >{showSecret ? "Hide root secret" : "Show root secret"}</button
      >
      <button type="button" class="secondary danger" onclick={forgetDevice}
        >Forget this device</button
      >
      {#if !account.sponsored_by}
        <button
          type="button"
          class="secondary danger"
          onclick={() => (deleting = true)}>Delete account</button
        >
      {/if}
    </div>
    <!-- Its sponsor's records point at it, so the sponsor deletes it. -->
    {#if account.sponsored_by}
      <p class="muted">
        Your desktop is provided by {account.sponsored_by.name}. Delete it
        there.
      </p>
    {/if}
    {#if showSecret}
      {@const rootSecret = loadRootSecret()}
      {#if rootSecret}
        <Secret {rootSecret} />
      {/if}
    {/if}
  </article>
</div>

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}

{#if deleting}
  <DeleteAccount
    awake={desktop?.state === "waking" || desktop?.state === "awake"}
    onclose={() => (deleting = false)}
  />
{/if}
