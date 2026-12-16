<script lang="ts">
import { onDestroy } from "svelte";
import * as api from "../../../lib/api";
import { checkBuild, reloadIfOutdated } from "../../../lib/build.svelte";
import Credits from "../../../lib/credits/Credits.svelte";
import { forgetStripeReturn } from "../../../lib/credits/stripe";
import {
  getTenant,
  type ProvisionKeyRequest,
  postProvision,
  postProvisionKey,
} from "../../../lib/desktop/api";
import type { SealedChannel } from "../../../lib/desktop/channel";
import { AWAKE_POLL_MS } from "../../../lib/desktop/deadline";
import {
  type Attested,
  openChannel,
  sealRootSecret,
  VerifierLoadError,
  verifyHost,
} from "../../../lib/desktop/desktop";
import { idleTimeout } from "../../../lib/desktop/idle";
import { openDesktop, type Step } from "../../../lib/desktop/open";
import { reconnect } from "../../../lib/desktop/reconnect";
import SleepNotice from "../../../lib/desktop/SleepNotice.svelte";
import { wakeFailureText, wakingText } from "../../../lib/desktop/wake";
import { short } from "../../../lib/format";
import { loadRootSecret } from "../../../lib/keys";
import Link from "../../../lib/Link.svelte";
import { bearer, session } from "../../../lib/session.svelte";
import { syncUnattended } from "../../../lib/unattended/unattended";
import Viewer, { type Closed } from "./Viewer.svelte";

/**
 * `/app/desktop`: wake the desktop if it's asleep, verify its host in the
 * browser once the host is ready, even while the desktop's disk attaches,
 * then open the desktop end to end, full-window, giving its host the
 * desktop's key first if it needs it. On arrival the page does all of it by
 * itself; after that, Open does. A desktop whose connection drops opens
 * again by itself, if it can.
 */

const PLATFORMS = {
  azure_cvm: "Azure confidential VM (Intel TDX)",
  tdx: "Intel TDX",
};

/** What the page says while it opens the desktop. */
const STEPS: Record<Step | "verifying", string> = {
  verifying: "Checking your desktop's host…",
  connecting: "Opening your desktop…",
  sending:
    "Sending your desktop's key to its host, encrypted so that only the host can read it…",
  attaching:
    "Waiting for your desktop's disk to reach its host, which can take a minute…",
  formatting:
    "Encrypting your new desktop's disk, so that only your root secret unlocks it, and starting your desktop, which can take half a minute…",
  unlocking:
    "Unlocking your disk and starting your desktop, which can take half a minute…",
  starting:
    "Unlocking your disk, or encrypting it if your desktop is new, and starting your desktop, which can take half a minute…",
};

/** The steps of a host starting the desktop, which first waits for its disk. */
const STARTING = new Set<Step | "verifying" | null>([
  "formatting",
  "unlocking",
  "starting",
]);

/** What the page says when the desktop closed without the user closing it. */
const TAMPERED =
  "A message from the host failed to verify, so the desktop closed.";
const DROPPED = "The connection to your desktop closed.";

/** How often a waking or sleeping desktop is looked at again. */
const POLL_MS = 1000;

/**
 * How long a verification of the host serves Open. A host whose hostd
 * restarted has a new certificate, so an older one is checked again.
 */
const VERIFIED_FOR_MS = 60_000;

let desktop = $state<api.Desktop | null>();
/**
 * The verified host, the tenant it was verified for (new each wake), and
 * when, in milliseconds since the epoch: 0 once an attempt failed.
 */
let verified = $state<{
  tenantId: string;
  attested: Attested;
  at: number;
} | null>(null);
let channel = $state<SealedChannel | null>(null);
/** Opens a channel for the open desktop's sound, under a session of its own. */
let openSound = $state<(() => Promise<SealedChannel>) | null>(null);
/** What the page is doing, if anything. */
let step = $state<Step | "verifying" | null>(null);
/** What the page says it's doing: while the disk attaches, that. */
const shownStep = $derived(
  desktop?.state === "waking" && STARTING.has(step) ? "attaching" : step,
);
let error = $state("");
/** Whether the page is opening the desktop again after it dropped. */
let reconnecting = $state(false);
/** Whether a wake was refused for want of credit, until one is accepted. */
let needsCredit = $state(false);
/** Whether the open desktop was left idle until it slept, until woken. */
let sleptIdle = $state(false);
/**
 * Whether the page wakes the desktop if it finds it asleep: until it has
 * woken it or seen it awake. One that falls asleep under it stays asleep.
 */
let autoWake = true;
/**
 * Whether the page opens the desktop once the relay reaches its host: until
 * it has tried. One the user closed, one that failed to open, or one that
 * falls asleep and wakes again under the page waits for Open.
 */
let autoOpen = true;
/** The tenant this page last verified the host for, failed or not. */
let checkedFor: string | null = null;
/** Whether the page is gone, which ends reconnecting. */
let destroyed = false;

onDestroy(() => {
  destroyed = true;
});

// The session loads after this page mounts.
$effect(() => {
  if (session.account) loadDesktop();
});

// A desktop on its way somewhere is looked at until it gets there.
$effect(() => {
  if (desktop?.state !== "waking" && desktop?.state !== "sleeping") return;
  const timer = setTimeout(loadDesktop, POLL_MS);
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

// An open desktop found going to sleep, or asleep, is closed, in case its
// host doesn't close it, as dev's doesn't for the fleet's sleep.
$effect(() => {
  const state = desktop?.state;
  if (channel && (state === "sleeping" || state === "asleep")) channel.close();
});

// A desktop's host is verified once per wake, before Open, as soon as the
// relay reaches it. The first time, the page opens the desktop, which
// verifies its host first.
$effect(() => {
  const tenantId = desktop?.placement?.tenant_id;
  if (!reachable(desktop) || !tenantId || checkedFor === tenantId) return;
  checkedFor = tenantId;
  if (autoOpen) {
    autoOpen = false;
    open(desktop);
    return;
  }
  run(async () => {
    await verify(desktop!);
  });
});

/**
 * Whether the relay reaches `desktop`'s host: once it's awake, or while it
 * wakes on a ready host, its disk attaching.
 */
function reachable(
  desktop: api.Desktop | null | undefined,
): desktop is api.Desktop {
  if (desktop?.state === "waking") return !!desktop.placement?.host_ready;
  return desktop?.state === "awake";
}

async function loadDesktop() {
  try {
    desktop = await api.getDesktop(await bearer());
  } catch (e) {
    if (e instanceof api.ApiError && e.status === 404) desktop = null;
    else error = api.errorMessage(e);
  }
  if (desktop?.state === "awake") {
    autoWake = false;
    forgetStripeReturn();
  }
  if (desktop?.state === "asleep" && autoWake) await wake();
}

async function wake() {
  autoWake = false;
  error = "";
  sleptIdle = false;
  try {
    desktop = await api.wakeDesktop(await bearer());
    needsCredit = false;
    forgetStripeReturn();
  } catch (e) {
    const code = e instanceof api.ApiError ? e.code : undefined;
    const forCredit =
      code === api.ErrorCode.TopupRequired ||
      code === api.ErrorCode.SleepingForBalance;
    // The credits card answers the first refusal for want of credit; a wake
    // tried again without it says why.
    if (forCredit && !needsCredit) needsCredit = true;
    else error = api.errorMessage(e, session.account);
  }
}

/** Runs `task`, showing its error if it fails. */
async function run(task: () => Promise<void>) {
  error = "";
  try {
    await task();
  } catch (e) {
    error = api.errorMessage(e, session.account);
    // The next Open checks the host again.
    if (verified) verified = { ...verified, at: 0 };
    // It fell asleep since this page loaded it.
    if (e instanceof api.ApiError && e.code === api.ErrorCode.NotAwake) {
      loadDesktop();
    }
  } finally {
    step = null;
  }
}

/** Verifies the host of the reachable `desktop`, for its tenant there. */
async function verify(desktop: api.Desktop): Promise<Attested> {
  const tenantId = desktop.placement!.tenant_id;
  step = "verifying";
  verified = null;
  let attested: Attested;
  try {
    attested = await verifyHost(await bearer(), desktop.instance_id);
  } catch (e) {
    // A deploy since this tab loaded may have taken its verifier, which a
    // reload brings back; the page then opens the desktop by itself.
    if (e instanceof VerifierLoadError) await reloadIfOutdated();
    if (e instanceof api.ApiError || e instanceof VerifierLoadError) throw e;
    throw new Error(
      `Your browser couldn't verify your desktop's host, so it won't open your desktop. ${api.errorMessage(e)}`,
    );
  }
  verified = { tenantId, attested, at: Date.now() };
  return attested;
}

function open(desktop: api.Desktop) {
  const instanceId = desktop.instance_id;
  const tenantId = desktop.placement!.tenant_id;
  // An earlier build may verify hosts by an earlier rule.
  void checkBuild();
  return run(async () => {
    const userKey = session.key;
    const rootSecret = loadRootSecret();
    if (!userKey || !rootSecret) throw new Error("Not signed in");
    const fresh =
      verified?.tenantId === tenantId &&
      Date.now() - verified.at < VERIFIED_FOR_MS;
    const cached = fresh ? verified!.attested : null;

    const keyRequest = (attested: Attested): ProvisionKeyRequest => ({
      tenant_id: tenantId,
      instance_id: instanceId,
      data_disk_id: desktop.data_disk_id,
      nonce: attested.nonce,
    });
    const opened = await openDesktop({
      awake: desktop.state === "awake",
      verify: async () => cached ?? verify(desktop),
      session: async (attested) =>
        openChannel(await bearer(), userKey, instanceId, tenantId, attested),
      tenant: async () => getTenant(await bearer(), instanceId),
      provisionKey: async (attested) =>
        postProvisionKey(await bearer(), instanceId, keyRequest(attested)),
      seal: (attested, key) =>
        sealRootSecret(attested, keyRequest(attested), key, rootSecret),
      provision: async (sealed) => {
        try {
          await postProvision(await bearer(), instanceId, sealed);
        } catch (e) {
          // Its key was replaced, as by Open in another tab.
          const code = e instanceof api.ApiError ? e.code : undefined;
          if (code !== api.ErrorCode.Rejection) throw e;
          throw new Error(
            "Opening your desktop was started again in another tab. Try again.",
          );
        }
      },
      onStep: (next) => {
        step = next;
      },
    });
    openSound = async () =>
      openChannel(
        await bearer(),
        userKey,
        instanceId,
        tenantId,
        opened.host,
        "audio",
      );
    channel = opened.channel;

    // Connecting leaves the deposit with the key service again, if the user
    // wants unattended wakes and the key service lost it, as it does when it
    // moves.
    if (session.account?.sponsored_by) {
      const synced = syncUnattended(await bearer(), rootSecret, desktop);
      synced.catch((e) => console.warn("Unattended wakes:", e));
    }
  });
}

/**
 * The desktop closed: by the user, or, if a message failed to verify, for
 * good. A dropped connection opens again by itself if it can, unless the
 * desktop went to sleep, as when it was left idle.
 */
async function closed(why: Closed) {
  channel = null;
  if (why === "tampered") error = TAMPERED;
  if (why !== "dropped" && why !== "idle") return;

  // The whole Open path again, while the desktop is awake.
  reconnecting = true;
  const opened = await reconnect(async () => {
    if (destroyed) return "stop";
    try {
      desktop = await api.getDesktop(await bearer());
    } catch {
      return "retry";
    }
    if (desktop.state !== "awake") return "stop";
    await open(desktop);
    return channel ? "opened" : "retry";
  });
  reconnecting = false;
  if (opened) return;
  // A desktop that is no longer awake shows as it is.
  error = desktop?.state === "awake" ? DROPPED : "";
  sleptIdle = why === "idle" && desktop?.state !== "awake";
}
</script>

{#if channel && openSound}
  <Viewer
    {channel}
    {openSound}
    sleepsAt={desktop?.sleeps_at}
    idleTimeoutSecs={desktop?.idle_timeout_secs}
    onclose={closed}
  />
{/if}

<h1>Your desktop</h1>

<SleepNotice sleepsAt={desktop?.sleeps_at} />

{#if session.account === null || desktop === null}
  <p>No desktop yet. <Link href="/app">Sign up or sign in</Link> first.</p>
{:else if desktop === undefined}
  <p class="muted" role="status">Loading…</p>
{:else if desktop.state === "coming_soon"}
  <p>
    Your desktop can't be opened yet. It will open here once the browser can
    verify the host it runs on.
  </p>
{:else if desktop.state === "asleep"}
  {#if needsCredit}
    <p>Add credit to start your desktop. It wakes as soon as a top-up is paid.</p>
    <div class="cards">
      <Credits onpaid={wake} />
    </div>
  {:else}
    <p>
      Your desktop is asleep.
      {#if sleptIdle && desktop.idle_timeout_secs}
        It went to sleep after {idleTimeout(desktop.idle_timeout_secs)} without
        input.
      {/if}
      {wakeFailureText(desktop)}
    </p>
  {/if}
  <div class="actions">
    <button type="button" class={[needsCredit && "secondary"]} onclick={wake}
      >Wake</button
    >
  </div>
{:else if desktop.state === "waking"}
  <p role="status">
    <span class="pill status waking">Waking</span>
    {wakingText(desktop)}
  </p>
{:else if desktop.state === "sleeping"}
  <p role="status">
    <span class="pill status sleeping">Going to sleep</span> Your desktop's
    host is closing it and detaching your disk.
  </p>
{:else if desktop.placement}
  <div class="cards">
    <article class="card wide">
      <h2>Host</h2>
      <p>
        Your browser checks what the host runs before it opens your desktop:
        a confidential VM running a published release, whose memory only that
        release can read.
      </p>
      {#if verified?.tenantId === desktop.placement.tenant_id}
        {@const { host, newerRelease } = verified.attested}
        <dl>
          <dt>Release</dt>
          <dd>
            {host.release}{#if host.image?.debug}, a debug image{/if}
          </dd>
          <dt>Platform</dt>
          <dd>
            {host.platform ? PLATFORMS[host.platform] : "None: fake evidence, for development"}
          </dd>
          <dt>Proof of cloud</dt>
          <dd>{host.proof_of_cloud ?? "None"}</dd>
          {#if host.tcb_status}
            <dt>TCB</dt>
            <dd>{host.tcb_status}</dd>
          {/if}
          {#if host.image}
            <dt>Image</dt>
            <dd class="mono">{short(host.image.image_id)}</dd>
          {/if}
        </dl>
        <!-- Else the notice of its deadline says so. -->
        {#if newerRelease && desktop.sleeps_at === undefined}
          <p>
            A newer release, {newerRelease}, is out. Your desktop moves to it
            the next time it sleeps and wakes.
          </p>
        {/if}
      {/if}

      <!-- Not while the page is opening the desktop by itself. -->
      {#if step === null && !reconnecting}
        <div class="actions">
          <button type="button" onclick={() => open(desktop!)}>Open</button>
        </div>
      {/if}
    </article>
  </div>
{/if}

{#if reconnecting}
  <p class="muted" role="status">Reconnecting to your desktop…</p>
{:else if shownStep}
  <p class="muted" role="status">{STEPS[shownStep]}</p>
{/if}
{#if error && !reconnecting}
  <p class="error" role="alert">{error}</p>
{/if}
