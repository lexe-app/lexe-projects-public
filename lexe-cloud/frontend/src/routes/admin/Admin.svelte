<script lang="ts">
import * as api from "../../lib/api";
import { usd } from "../../lib/credits/money";
import { ago, date, gb, gib, short } from "../../lib/format";
import { bearer, session } from "../../lib/session.svelte";
import NotFound from "../NotFound.svelte";
import Adjust from "./Adjust.svelte";
import Delete from "./Delete.svelte";
import {
  belongsTo,
  disksSummary,
  diskType,
  shortName,
  sortDisks,
  strayKind,
} from "./disks";
import Invites from "./Invites.svelte";
import Tile from "./Tile.svelte";
import { matchesUser } from "./users";

/**
 * `/admin`: the live fleet, its disks, the users and invites. Not found for
 * other accounts.
 */

/** How often the page refreshes, until the backend pushes updates. */
const POLL_MS = 2000;

let fleet = $state<api.FleetResponse>();
let users = $state<api.UsersResponse>();
let invites = $state<api.InviteRow[]>();
let updatedAt = $state(0);
let error = $state("");
/** Not polled, as listing them takes three calls to the cloud. */
let disks = $state<api.DisksResponse>();
let loadingDisks = $state(false);
let disksError = $state("");
/** The users table's filter, as typed. */
let filter = $state("");
/** The user whose credit is being adjusted. */
let adjusting = $state<api.UserRow | null>(null);
/** The frozen user whose account is being deleted. */
let deleting = $state<api.UserRow | null>(null);

$effect(() => {
  if (!session.account?.admin) return;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const refresh = async () => {
    try {
      const token = await bearer();
      const [nextFleet, nextUsers, nextInvites] = await Promise.all([
        api.getFleet(token),
        api.getUsers(token),
        api.getInvites(token),
      ]);
      fleet = nextFleet;
      users = nextUsers;
      invites = nextInvites.invites;
      updatedAt = Date.now() / 1000;
      error = "";
    } catch (e) {
      error = api.errorMessage(e);
    }
    if (!stopped) timer = setTimeout(refresh, POLL_MS);
  };
  refresh();
  loadDisks();
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
});

/** Loads the disks, as when the page opens and after a deletion. */
async function loadDisks() {
  loadingDisks = true;
  try {
    disks = await api.getDisks(await bearer());
    disksError = "";
  } catch (e) {
    disksError = api.errorMessage(e);
  } finally {
    loadingDisks = false;
  }
}

/** How the page names each host tier. */
const TIER_LABELS: Record<api.HostTier, string> = {
  shared: "Shared",
  dedicated: "Dedicated",
  service_only: "Service only",
};

/**
 * Every container beside its host: each desktop's, then each home's awake
 * without its desktop, which the fleet reports no load for.
 */
const tenants = $derived(
  fleet?.hosts.flatMap((host) => [
    ...host.tenants.map((tenant) => ({
      ...tenant,
      id: tenant.tenant_id,
      kind: "Desktop",
      host_id: host.host_id,
    })),
    ...host.service_only.map((home) => ({
      ...home,
      kind: TIER_LABELS.service_only,
      load: null,
      sent_bytes: null,
      host_id: host.host_id,
    })),
  ]) ?? [],
);
const awake = $derived(tenants.filter((t) => t.state === "awake").length);

const shownUsers = $derived(
  users?.users.filter((user) => matchesUser(user, filter)) ?? [],
);

const shownDisks = $derived(sortDisks(disks?.disks ?? []));
const disksLine = $derived(disksSummary(disks?.disks ?? []));

/** How many hosts are in each state, as `2 ready, 1 draining`. */
const hostStates = $derived.by(() => {
  const counts = new Map<string, number>();
  for (const host of fleet?.hosts ?? []) {
    counts.set(host.state, (counts.get(host.state) ?? 0) + 1);
  }
  return [...counts].map(([state, n]) => `${n} ${state}`).join(", ");
});

/** A host's measurements but the platform tag, as `pcr4 1a2b3c4d…`. */
function measurements(m: api.Measurements): [string, string][] {
  return Object.entries(m).filter(([name]) => name !== "platform");
}

/** The kill switch: freezes `user` and sleeps their desktop, or undoes it. */
async function toggleFrozen(user: api.UserRow) {
  const frozen = user.frozen_at === null;
  const sure =
    !frozen ||
    confirm(
      `Freeze ${short(user.user_pk)}? Their desktop goes to sleep now, and stays asleep until you unfreeze them.`,
    );
  if (!sure) return;
  try {
    await api.setFrozen(await bearer(), user.user_pk, frozen);
  } catch (e) {
    error = api.errorMessage(e);
  }
}

/** Makes `user` a sponsor, by a name its users see, or renames it. */
async function nameSponsor(user: api.UserRow) {
  const name = prompt(
    `Sponsor name for ${short(user.user_pk)}, as its users see it: "Provided by <name>".`,
    user.sponsor_name ?? "",
  )?.trim();
  if (!name) return;
  if (name.length > api.MAX_SPONSOR_NAME_LEN) {
    error = `A sponsor name is at most ${api.MAX_SPONSOR_NAME_LEN} characters.`;
    return;
  }
  try {
    await api.setSponsor(await bearer(), user.user_pk, name);
    await reloadUsers();
  } catch (e) {
    error = api.errorMessage(e);
  }
}

/** Closes the adjustment, reloading the users at once if it was made. */
async function adjusted(done: boolean) {
  adjusting = null;
  if (done) await reloadUsers();
}

/** Closes the deletion, reloading the users and the disks if it was made. */
async function deleted(done: boolean) {
  deleting = null;
  if (done) await Promise.all([reloadUsers(), loadDisks()]);
}

async function reloadInvites() {
  try {
    invites = (await api.getInvites(await bearer())).invites;
  } catch (e) {
    error = api.errorMessage(e);
  }
}

async function reloadUsers() {
  try {
    users = await api.getUsers(await bearer());
  } catch (e) {
    error = api.errorMessage(e);
  }
}
</script>

{#if session.account === undefined}
  <p class="muted" role="status">Loading…</p>
{:else if !session.account?.admin}
  <NotFound />
{:else}
  <div class="title-row">
    <h1>Fleet</h1>
    <p class="muted live" role="status">
      {#if error}
        <span class="error">{error}</span>
      {:else if updatedAt}
        <span class="dot" aria-hidden="true"></span> Live, every {POLL_MS / 1000}
        s
      {:else}
        Loading…
      {/if}
    </p>
  </div>

  {#if fleet && users && invites}
    <div class="tiles">
      <Tile label="Hosts" value={fleet.hosts.length} detail={hostStates} />
      <Tile
        label="Containers awake"
        value={`${awake} / ${tenants.length}`}
      />
      <Tile
        label="Users"
        value={users.counts.total}
        detail={`${users.counts.last_day} today, ${users.counts.last_week} this week`}
      />
      <Tile
        label="With email"
        value={users.counts.with_email}
      />
    </div>

    <h2>Hosts</h2>
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">Host</th>
            <th scope="col">State</th>
            <th scope="col">Tier</th>
            <th scope="col">Release</th>
            <th scope="col">Measurements</th>
            <th scope="col">Attestation</th>
            <th scope="col">Containers</th>
            <th scope="col">CPU</th>
            <th scope="col">Memory</th>
            <th scope="col">Booted</th>
          </tr>
        </thead>
        <tbody>
          {#each fleet.hosts as host (host.host_id)}
            <tr>
              <td class="mono">{short(host.host_id)}</td>
              <td>
                <span class={["pill", host.state]}>{host.state}</span>
                {#if host.key_host}<span class="pill">key host</span>{/if}
              </td>
              <td>{TIER_LABELS[host.tier]}</td>
              <td>{host.release}</td>
              <td class="mono small">
                {#if host.measurements}
                  <span class="muted">{host.measurements.platform}</span>
                  {#each measurements(host.measurements) as [name, value] (name)}
                    <br />{name} {short(value)}
                  {/each}
                {:else}
                  <span class="muted">Unknown release</span>
                {/if}
              </td>
              <td class="small">
                {#if !host.attestation}
                  <span class="muted">Not yet</span>
                {:else if host.attestation.error}
                  <span class="error" title={host.attestation.error}
                    >Failed {ago(host.attestation.checked_at)}</span
                  >
                {:else}
                  <span title={date(host.attestation.checked_at)}
                    >Verified {ago(host.attestation.checked_at)}</span
                  >
                {/if}
              </td>
              <td
                >{host.tenants.length + host.service_only.length} / {host.capacity}</td
              >
              {#if host.load}
                <td>
                  <span
                    class="meter"
                    style:--fill={`${host.load.cpu_percent}%`}
                  ></span>
                  {host.load.cpu_percent}%
                </td>
                <td
                  >{gib(host.load.mem_used_mib)} / {gib(
                    host.load.mem_total_mib,
                  )}</td
                >
              {:else}
                <td class="muted">—</td>
                <td class="muted">—</td>
              {/if}
              <td title={date(host.booted_at)}>{ago(host.booted_at)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    <h2>Containers</h2>
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">Container</th>
            <th scope="col">Kind</th>
            <th scope="col">User</th>
            <th scope="col">Instance</th>
            <th scope="col">Host</th>
            <th scope="col">State</th>
            <th scope="col">On the host</th>
            <th scope="col">CPU</th>
            <th scope="col">Memory</th>
            <th scope="col">Sent</th>
          </tr>
        </thead>
        <tbody>
          {#each tenants as tenant (`${tenant.kind} ${tenant.id}`)}
            <tr>
              <td class="mono">{short(tenant.id)}</td>
              <td>{tenant.kind}</td>
              <td class="mono">{short(tenant.user_pk)}</td>
              <td class="mono">{short(tenant.instance_id)}</td>
              <td class="mono">{short(tenant.host_id)}</td>
              <td><span class={["pill", tenant.state]}>{tenant.state}</span></td>
              <td class="small">
                {#if tenant.provisioned?.state === "failed"}
                  <span class="error" title={tenant.provisioned.message}
                    >failed</span
                  >
                {:else if tenant.provisioned}
                  {tenant.provisioned.state}
                {:else}
                  <span class="muted">Not provisioned</span>
                {/if}
              </td>
              {#if tenant.load}
                <td>{tenant.load.cpu_percent}%</td>
                <td>{gib(tenant.load.mem_used_mib)}</td>
              {:else}
                <td class="muted">—</td>
                <td class="muted">—</td>
              {/if}
              {#if tenant.sent_bytes === null}
                <td class="muted">—</td>
              {:else}
                <td>{gb(tenant.sent_bytes)}</td>
              {/if}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    <h2>Releases</h2>
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">Version</th>
            <th scope="col">Image</th>
            <th scope="col">Released</th>
            <th scope="col">Hosts</th>
          </tr>
        </thead>
        <tbody>
          {#each fleet.releases as release (release.version)}
            <tr>
              <td>
                {release.version}
                <span class={["pill", release.status]}>{release.status}</span>
                {#if release.debug}<span class="pill">debug</span>{/if}
              </td>
              <td class="mono">{short(release.image_id)}</td>
              <td>{release.release_date}</td>
              <td>{release.hosts}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    <div class="title-row">
      <h2>Disks</h2>
      <button
        type="button"
        class="secondary small"
        disabled={loadingDisks}
        onclick={loadDisks}>{loadingDisks ? "Loading…" : "Reload"}</button
      >
    </div>
    {#if disksError}
      <p class="error" role="alert">{disksError}</p>
    {/if}
    {#if disks}
      <p class="small">
        {disksLine.total}
        <span class:error={disksLine.warning}>{disksLine.status}</span>
      </p>
      <div class="table-scroll">
        <table class="disks">
          <thead>
            <tr>
              <th scope="col">Disk</th>
              <th scope="col">Belongs to</th>
              <th scope="col">Size</th>
              <th scope="col">Type</th>
              <th scope="col">Attached to</th>
              <th scope="col">Created</th>
            </tr>
          </thead>
          <tbody>
            {#each shownDisks as disk (disk.name)}
              {@const owner = belongsTo(disk, users.users)}
              <tr>
                <td class="mono" title={disk.name}>{shortName(disk.name)}</td>
                <td class:error={owner.warning}>{owner.text}</td>
                {#if disk.cloud}
                  <td>{disk.cloud.size_gb} GB</td>
                  <td>{diskType(disk.cloud.sku)}</td>
                  {#if disk.cloud.attached_to}
                    <td class="mono" title={disk.cloud.attached_to}
                      >{shortName(disk.cloud.attached_to)}</td
                    >
                  {:else}
                    <td class="muted">—</td>
                  {/if}
                  <td title={date(disk.cloud.created_at)}
                    >{ago(disk.cloud.created_at)}</td
                  >
                {:else}
                  <td class="muted">—</td>
                  <td class="error">Missing</td>
                  <td class="muted">—</td>
                  <td class="muted">—</td>
                {/if}
              </tr>
            {:else}
              <tr>
                <td colspan="6" class="muted">No disks.</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      {#if disks.strays.length}
        <p class="small error">These belong to no host:</p>
        <ul class="small error strays">
          {#each disks.strays as stray (`${stray.kind} ${stray.name}`)}
            <li>{strayKind(stray.kind)} <span class="mono">{stray.name}</span></li>
          {/each}
        </ul>
      {/if}
    {:else if !disksError}
      <p class="muted small" role="status">Loading…</p>
    {/if}

    <Invites {invites} onchange={reloadInvites} />

    <div class="title-row users-title">
      <h2>Users</h2>
      <input
        type="search"
        placeholder="Pubkey or email"
        aria-label="Filter users by account pubkey or email"
        bind:value={filter}
      />
    </div>
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">User</th>
            <th scope="col">Email</th>
            <th scope="col">Signed up by</th>
            <th scope="col">Balance</th>
            <th scope="col">Desktops</th>
            <th scope="col">Sent</th>
            <th scope="col">Signed up</th>
            <th scope="col">Sponsor</th>
            <th scope="col">Frozen</th>
          </tr>
        </thead>
        <tbody>
          {#each shownUsers as user (user.user_pk)}
            <tr>
              <td class="mono" title={user.user_pk}>
                {short(user.user_pk)}
                {#if user.admin}<span class="pill">admin</span>{/if}
              </td>
              <td>
                {user.email ?? ""}
                {#if user.email && !user.email_verified}
                  <span class="pill unverified">unverified</span>
                {/if}
              </td>
              <td>{user.gate_email ?? ""}</td>
              <td class="balance">
                <span class:error={user.balance_cents < 0}
                  >{usd(user.balance_cents)}</span
                >
                <button
                  type="button"
                  class="secondary small"
                  onclick={() => (adjusting = user)}>Adjust</button
                >
              </td>
              <td class="desktops">
                {user.desktops}
                {#if user.sponsored_by}
                  <span class="muted" title={user.sponsored_by.user_pk}
                    >by {user.sponsored_by.name}</span
                  >
                {/if}
                {#if user.disk_expiry?.kind === "due"}
                  <span class="expiry error"
                    >Disk expires {date(user.disk_expiry.deletes_at)}</span
                  >
                {:else if user.disk_expiry?.kind === "deleted"}
                  <span class="expiry muted"
                    >Disk expired {date(user.disk_expiry.deleted_at)}</span
                  >
                {/if}
              </td>
              <td>{gb(user.sent_bytes)}</td>
              <td title={date(user.created_at)}>{ago(user.created_at)}</td>
              <td class="sponsor">
                {user.sponsor_name ?? ""}
                <button
                  type="button"
                  class="secondary small"
                  onclick={() => nameSponsor(user)}
                  >{user.sponsor_name === null ? "Make sponsor" : "Rename"}</button
                >
              </td>
              <td>
                {#if user.frozen_at !== null}
                  <span class="error" title={date(user.frozen_at)}
                    >{ago(user.frozen_at)}</span
                  >
                {/if}
                <button
                  type="button"
                  class="secondary small"
                  class:danger={user.frozen_at === null}
                  onclick={() => toggleFrozen(user)}
                  >{user.frozen_at === null ? "Freeze" : "Unfreeze"}</button
                >
                {#if user.frozen_at !== null}
                  <button
                    type="button"
                    class="secondary small danger"
                    onclick={() => (deleting = user)}>Delete</button
                  >
                {/if}
              </td>
            </tr>
          {:else}
            <tr>
              <td colspan="9" class="muted">No user matches.</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}

  {#if adjusting}
    <Adjust user={adjusting} onclose={adjusted} />
  {/if}
  {#if deleting}
    <Delete user={deleting} onclose={deleted} />
  {/if}
{/if}

<style>
  .users-title {
    flex-wrap: wrap;
    gap: 0 1rem;
  }

  /* Spaced from the table as the heading is. */
  .users-title input {
    flex: 0 1 18rem;
    min-width: 0;
    margin-bottom: 0.75rem;
    padding-block: 0.375rem;
    font-size: 0.875rem;
  }

  .balance {
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .desktops,
  .sponsor {
    white-space: nowrap;
  }

  .expiry {
    display: block;
  }

  /* Scrolled sideways rather than wrapped at each hyphen in a name. */
  .disks td {
    white-space: nowrap;
  }

  .strays {
    margin: 0;
    padding-inline-start: 1.25rem;
    overflow-wrap: anywhere;
  }
</style>
