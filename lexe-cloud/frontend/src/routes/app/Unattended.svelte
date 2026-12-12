<script lang="ts">
import { onMount } from "svelte";
import * as api from "../../lib/api";
import { date, short } from "../../lib/format";
import { loadRootSecret } from "../../lib/keys";
import { bearer } from "../../lib/session.svelte";
import {
  keptView,
  setUnattended,
  syncUnattended,
  type Unattended,
} from "../../lib/unattended/unattended";

/** A sponsored desktop, and who provides it. */
let { desktop, sponsor }: { desktop: api.Desktop; sponsor: api.Sponsor } =
  $props();

let unattended = $state<Unattended | null>(null);
/** What this browser keeps, shown until the key service answers, or if it
 * can't be reached. */
let kept = $state<Pick<Unattended, "earlier" | "releases"> | null>(null);
const earlier = $derived((unattended ?? kept)?.earlier ?? []);
const releases = $derived((unattended ?? kept)?.releases ?? []);
let busy = $state(false);
let error = $state("");

// The key service may lose the deposit, as when its key host goes with no
// handoff, so each load follows it, and leaves it again if the user wants.
onMount(() =>
  run(async (token, rootSecret) => {
    kept = keptView(rootSecret);
    unattended = await syncUnattended(token, rootSecret, desktop);
  }),
);

async function run(
  task: (token: string, rootSecret: Uint8Array) => Promise<void>,
) {
  busy = true;
  error = "";
  try {
    const rootSecret = loadRootSecret();
    if (!rootSecret) throw new Error("Not signed in");
    await task(await bearer(), rootSecret);
  } catch (e) {
    error = api.errorMessage(e);
  } finally {
    busy = false;
  }
}

function allow(on: boolean) {
  run(async (token, rootSecret) => {
    unattended = await setUnattended(token, rootSecret, desktop, on);
  });
}
</script>

<article class="card wide">
  <h2>Unattended wakes</h2>
  <p>
    {sponsor.name} can wake your desktop while you're away, to run work you
    scheduled, if you allow it here.
  </p>
  <p class="muted">
    Your browser then leaves your desktop's key with lexe.cloud's key service:
    a host your browser checks first, which keeps the key in memory only, for
    30 days at most. It gives it only to a checked host running your desktop,
    for one wake at a time, or, when lexe.cloud updates its hosts, to the
    checked host that takes its place. Below are the wakes this browser has
    read from the key service. If the key service ever loses your desktop's
    key, unattended wakes stop until you next open this page.
  </p>
  {#if unattended?.offElsewhere}
    <p class="warning">
      You turned unattended wakes off in another browser, so this one no
      longer leaves your desktop's key with the key service.
    </p>
  {/if}
  <!-- Off isn't shown while the key service hasn't said. -->
  {#if unattended !== null || busy}
    <label class="check">
      <input
        type="checkbox"
        checked={unattended?.deposit != null}
        disabled={busy || unattended === null}
        onchange={(e) => allow(e.currentTarget.checked)}
      />
      Allow unattended wakes
    </label>
  {/if}
  {#if unattended === null && busy}
    <p class="muted" role="status">Checking lexe.cloud's key service…</p>
  {:else if unattended?.deposit}
    {@const deposit = unattended.deposit}
    <p class="muted">
      On since {date(deposit.deposited_at)}{#if deposit.service}, for
        {deposit.service}{/if}, until {date(deposit.expires_at)} unless this
      page renews it, on key service host
      <span class="mono" title={unattended.keyHost}>{short(unattended.keyHost)}</span>.
    </p>
  {/if}
  {#if unattended?.unpinned}
    <p class="warning">
      This browser has no record of a deposit of your desktop's key. One made
      from another browser or app may last until it expires, up to 30 days
      after it was made, and can only be withdrawn from where it was made.
    </p>
  {/if}
  {#each earlier as copy (copy.cert_key)}
    <p class="warning">
      An earlier copy of your desktop's key, on key service host
      <span class="mono" title={copy.cert_key}>{short(copy.cert_key)}</span>,
      which can no longer be reached, lasts until {date(copy.expires_at)}.
      Turning unattended wakes off here doesn't reach it.
    </p>
  {/each}

  <h3>Unattended wakes so far</h3>
  {#if !releases.length}
    <p class="muted">None.</p>
  {:else}
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">When</th>
            <th scope="col">Release</th>
            <th scope="col">Host</th>
            <th scope="col">Container</th>
          </tr>
        </thead>
        <tbody>
          {#each [...releases].reverse() as release (`${release.at}:${release.tenant_id}`)}
            <tr>
              <td>{date(release.at)}</td>
              <td>{release.release}</td>
              <td class="mono" title={release.host}>{short(release.host)}</td>
              <td class="mono">{short(release.tenant_id)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <p class="muted small">
      As lexe.cloud's key service signed them, and kept by this browser in
      case the key service loses them. Wakes another browser read from a key
      service host this one no longer reaches are not here.
    </p>
  {/if}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
</article>
