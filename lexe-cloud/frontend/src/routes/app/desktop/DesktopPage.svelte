<script lang="ts">
import { onDestroy } from "svelte";
import * as api from "../../../lib/api";
import { checkBuild, reloadIfOutdated } from "../../../lib/build.svelte";
import Credits from "../../../lib/credits/Credits.svelte";
import { forgetStripeReturn } from "../../../lib/credits/stripe";
import type { SealedChannel } from "../../../lib/desktop/channel";
import { AWAKE_POLL_MS } from "../../../lib/desktop/deadline";
import {
  type Attested,
  connectDesktop,
  desktopWake,
  VerifierLoadError,
  verifyHost,
  type Wake,
} from "../../../lib/desktop/desktop";
import { idleTimeout } from "../../../lib/desktop/idle";
import type { Step } from "../../../lib/desktop/open";
import {
  idleSleep,
  reconnect,
  retryWake,
  sameWake,
} from "../../../lib/desktop/reconnect";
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

let desktop = $state<api.Desktop | null>();
const target = $derived(
  session.account && session.key && desktop?.placement && reachable(desktop)
    ? desktopWake(desktop, session.key)
    : null,
);
// Stable across polls until the placement or account changes.
let activeWake = $state.raw<Wake | null>(null);
// For display only. Even an immediate reconnect gets its own challenge.
let verified = $state.raw<Attested | null>(null);
interface Connection {
  wake: Wake;
  channel: SealedChannel;
  openSound: () => Promise<SealedChannel>;
}
let connection = $state.raw<Connection | null>(null);
/** What the page is doing, if anything. */
let step = $state<Step | "verifying" | null>(null);
/** What the page says it's doing: while the disk attaches, that. */
const shownStep = $derived(
  desktop?.state === "waking" && STARTING.has(step) ? "attaching" : step,
);
let error = $state("");
/** Whether the page is opening the desktop again after it dropped. */
let reconnecting = $state.raw<Connection | null>(null);
/** Whether a wake was refused for want of credit, until one is accepted. */
let needsCredit = $state(false);
/** Remember an idle disconnect while the next poll determines why it closed. */
let idleWake = $state.raw<Wake | null>(null);
const sleptIdle = $derived(
  idleWake && session.account && idleSleep(idleWake, session.key?.userPk, desktop),
);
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

function current(wake: Wake): boolean {
  return !destroyed && activeWake === wake && sameWake(target, wake);
}

// Sleep cancels a reconnect, but its explanation survives until the next wake.
$effect(() => {
  if (!idleWake || sleptIdle) return;
  if (reconnecting?.wake !== idleWake || !current(idleWake)) idleWake = null;
});

$effect(() => {
  const wake = target;
  if (activeWake === wake || (activeWake && sameWake(wake, activeWake))) return;

  // Invalidate before closing. Even a synchronous disconnect callback
  // must not reconnect an old channel to a new desktop.
  activeWake = wake;
  verified = null;
  step = null;
  reconnecting = null;
  const previous = connection;
  connection = null;
  previous?.channel.close();

  if (!wake) return;
  if (autoOpen) {
    autoOpen = false;
    open(wake);
    return;
  }
  run(wake, async () => {
    step = "verifying";
    const attested = await verifyHost(await bearer(), wake);
    if (current(wake)) verified = attested;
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
  idleWake = null;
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
async function run(wake: Wake, task: () => Promise<void>) {
  error = "";
  try {
    await task();
  } catch (e) {
    if (!current(wake)) return;
    // After a deploy the verifier may be available only in the new build.
    if (e instanceof VerifierLoadError) await reloadIfOutdated();
    error = api.errorMessage(e, session.account);
    // It fell asleep since this page loaded it.
    if (e instanceof api.ApiError && e.code === api.ErrorCode.NotAwake) {
      loadDesktop();
    }
  } finally {
    if (current(wake)) step = null;
  }
}

function open(wake: Wake) {
  void checkBuild();
  return run(wake, async () => {
    const rootSecret = loadRootSecret();
    if (!rootSecret) throw new Error("Not signed in");
    const token = async () => {
      const token = await bearer();
      if (!current(wake)) throw new Error("Your desktop changed. Open it again.");
      return token;
    };
    const opening = desktop!;
    verified = null;
    step = "verifying";
    const opened = await connectDesktop(
      wake,
      opening.state === "awake",
      rootSecret,
      token,
      (next) => {
        if (current(wake)) step = next;
      },
    );
    if (!current(wake)) {
      opened.channel.close();
      return;
    }
    verified = opened.attested;
    connection = { wake, channel: opened.channel, openSound: opened.openSound };

    // Connecting leaves the deposit with the key service again, if the user
    // wants unattended wakes and the key service lost it, as it does when it
    // moves.
    if (session.account?.sponsored_by) {
      const synced = syncUnattended(await token(), rootSecret, opening);
      synced.catch((e) => console.warn("Unattended wakes:", e));
    }
  });
}

/**
 * The desktop closed: by the user, or, if a message failed to verify, for
 * good. A dropped connection opens again by itself if it can, unless the
 * desktop went to sleep, as when it was left idle.
 */
async function closed(channel: SealedChannel, why: Closed) {
  const previous = connection;
  if (previous?.channel !== channel) return;
  connection = null;
  if (why === "tampered") error = TAMPERED;
  if (why !== "dropped" && why !== "idle") return;

  const { wake } = previous;
  if (why === "idle") idleWake = wake;
  if (!current(wake)) return;
  reconnecting = previous;
  const active = () =>
    reconnecting === previous && current(wake) && desktop?.state === "awake"
      ? target
      : null;
  const opened = await reconnect(() =>
    retryWake(
      wake,
      active,
      async () => {
        const next = await api.getDesktop(await bearer());
        if (active()) desktop = next;
      },
      async (original) => {
        await open(original);
        return connection !== null;
      },
    ),
  );
  if (reconnecting !== previous) return;
  reconnecting = null;
  if (opened) return;
  // A desktop that is no longer awake shows as it is.
  error = desktop?.state === "awake" ? DROPPED : "";
}
</script>

{#if connection}
  <Viewer
    channel={connection.channel}
    openSound={connection.openSound}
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
      {#if verified && activeWake && current(activeWake)}
        {@const { host, newerRelease } = verified}
        <dl>
          <dt>Release</dt>
          <dd>
            {host.release}{#if host.image?.debug}, a debug image{/if}
          </dd>
          <dt>Platform</dt>
          <dd>
            {host.platform ? PLATFORMS[host.platform] : "None: fake evidence, for development"}
          </dd>
          <dt>Desktop reservation</dt>
          <dd>
            {#if host.admission === "wake"}
              Verified for your account on this boot
            {:else if host.platform}
              Unverified on this legacy release
            {:else}
              Unverified with fake evidence
            {/if}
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
      {#if activeWake && step === null && !reconnecting && !connection}
        <div class="actions">
          <button type="button" onclick={() => open(activeWake!)}>Open</button>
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
