<script lang="ts" module>
/**
 * Why the desktop closed: the user closed it, a message from the host failed
 * to verify, the connection dropped once the desktop was left idle until the
 * fleet puts it to sleep, or it dropped otherwise.
 */
export type Closed = "user" | "tampered" | "idle" | "dropped";
</script>

<script lang="ts">
import RFB from "@novnc/novnc";
import { onMount } from "svelte";
import type { Timestamp } from "../../../lib/api";
import type { SealedChannel } from "../../../lib/desktop/channel";
import {
  DesktopClipboard,
  isMac,
  MAX_CUT_TEXT,
} from "../../../lib/desktop/clipboard";
import { countdown, IdleTimer } from "../../../lib/desktop/idle";
import SleepNotice from "../../../lib/desktop/SleepNotice.svelte";
import { DesktopSound } from "../../../lib/desktop/sound.svelte";

/**
 * The desktop, full-window, in noVNC over the sealed channel, between a slim
 * bar of the page's own, with its controls and why a paste went nowhere, and
 * the notice of its deadline to sleep, if it has one: each takes its own room,
 * so that nothing covers the desktop but a warning that it is about to sleep.
 * Its user's input keeps it awake, as the viewer reports it; left idle near
 * its idle timeout, `idleTimeoutSecs`, the warning counts down to its sleep.
 * Once the screen is open, so is its sound, if it has any, through
 * `openSound`; it plays from the first click or key in the viewer.
 */
let {
  channel,
  openSound,
  sleepsAt,
  idleTimeoutSecs,
  onclose,
}: {
  channel: SealedChannel;
  openSound: () => Promise<SealedChannel>;
  sleepsAt: Timestamp | undefined;
  idleTimeoutSecs: number | undefined;
  onclose: (channel: SealedChannel, closed: Closed) => void;
} = $props();

/** How long the page says why a paste went nowhere. */
const NOTICE_MS = 5000;

/** The input that keeps the desktop awake: keys, pointer, wheel and touch. */
const INPUTS = ["keydown", "pointerdown", "pointermove", "wheel", "touchstart"];
/** How often the warning's count moves, and input that waited is reported. */
const TICK_MS = 1000;

/**
 * The JPEG quality level the desktop is asked for, against noVNC's 6. Xvnc
 * sends any changed part with more than 96 colours (photos, video, most text
 * a browser draws) as JPEG: at 2, quality 41 with colour at half resolution,
 * against 79 at full. A part that stops changing is sent again near-lossless,
 * so this trades how a moving screen looks for what it sends; a still screen
 * looks the same.
 */
const QUALITY_LEVEL = 2;

let screen: HTMLDivElement;
let rfb: RFB | undefined;
let clipboard: DesktopClipboard | undefined;
let sound = $state<DesktopSound | null>(null);
let closing = false;
/** Whether the page was left, which closed the desktop until it is back. */
let left = false;
/** Why a paste went nowhere, for a while. */
let notice = $state("");
/** When to report input, and to warn of the sleep. */
let idle: IdleTimer;
/** How long until the desktop sleeps, while the viewer warns of it. */
let warning = $state<number | null>(null);
/** The tab's title as the page set it, which the warning's count leads. */
const title = document.title;

onMount(() => {
  // A disconnect may arrive after the page has replaced this channel.
  const mounted = channel;
  rfb = new RFB(screen, mounted, { shared: true });
  rfb.scaleViewport = true;
  rfb.resizeSession = true;
  rfb.qualityLevel = QUALITY_LEVEL;
  rfb.addEventListener("connect", () => {
    sound = new DesktopSound(openSound);
  });
  rfb.addEventListener("disconnect", () => {
    if (left) return;
    onclose(mounted, closing ? "user" : dropped(mounted));
  });

  // The clipboard takes what the desktop copies, and sees keys before noVNC,
  // which listens on its canvas.
  clipboard = new DesktopClipboard(rfb, isMac());
  rfb.addEventListener("clipboard", (e) => clipboard?.copied(e.detail.text));
  screen.addEventListener("keydown", (e) => clipboard?.keydown(e), true);
  screen.addEventListener("keyup", (e) => clipboard?.keyup(e), true);

  // Browsers start sound only after a click or a key. noVNC stops the
  // events it handles, so the viewer sees them first.
  for (const type of ["pointerdown", "pointerup", "keydown"]) {
    screen.addEventListener(type, () => sound?.start(), true);
  }

  // It may open in a hidden tab, as a reconnect may.
  holdWhileHidden();

  // Any input in the tab, which the viewer covers, is its user's.
  idle = new IdleTimer(channel.openedAt);
  const options = { capture: true, passive: true };
  for (const type of INPUTS) window.addEventListener(type, input, options);
  const ticks = setInterval(tick, TICK_MS);

  // The page behind has nothing to scroll to while the viewer covers it, and
  // its scrollbar would take room from the desktop.
  const root = document.documentElement;
  const overflow = root.style.overflow;
  root.style.overflow = "hidden";

  return () => {
    rfb?.disconnect();
    sound?.close();
    root.style.overflow = overflow;
    for (const type of INPUTS) window.removeEventListener(type, input, options);
    clearInterval(ticks);
  };
});

// The warning's count leads the tab's title too.
$effect(() => {
  if (warning === null) return;
  document.title = `Sleeps in ${countdown(warning)} · ${title}`;
  return () => {
    document.title = title;
  };
});

// A notice goes after a while.
$effect(() => {
  if (!notice) return;
  const timer = setTimeout(() => (notice = ""), NOTICE_MS);
  return () => clearTimeout(timer);
});

/**
 * Notes the user's input, reporting it at once after a keepalive without a
 * report, which ends any warning.
 */
function input() {
  const now = Date.now();
  if (!idle.input(now)) return;
  channel.reportInput();
  warning = idle.warning(now, idleTimeoutSecs);
}

/** Reports input that waited for its turn, and moves the warning along. */
function tick() {
  const now = Date.now();
  if (idle.due(now)) channel.reportInput();
  warning = idle.warning(now, idleTimeoutSecs);
}

/** Why the desktop closed, as the user didn't close it. */
function dropped(channel: SealedChannel): Closed {
  if (channel.tampered) return "tampered";
  // Once the count has run out, the fleet puts it to sleep, which closes it.
  return idle.warning(Date.now(), idleTimeoutSecs) === 0 ? "idle" : "dropped";
}

/**
 * The browser pasted somewhere in the page, which goes to the desktop while
 * the desktop has the keyboard. Chromium fires the paste at the element with
 * focus, noVNC's canvas, but Firefox at the page's selection, or at its body
 * without one, so the viewer listens on the document.
 */
function paste(event: ClipboardEvent) {
  if (!screen.contains(document.activeElement)) return;

  event.preventDefault();
  const text = event.clipboardData?.getData("text/plain") ?? "";
  if (clipboard?.paste(text) === "too-long") {
    const kb = MAX_CUT_TEXT / 1024;
    notice = `Not pasted: the desktop takes at most ${kb} KB of text.`;
  }
}

/**
 * Holds the desktop's stream while the tab is hidden, so that nothing
 * nobody sees, such as a playing video, goes on arriving.
 */
function holdWhileHidden() {
  if (document.hidden) channel.pause();
  else channel.resume();
}

function close() {
  closing = true;
  rfb?.disconnect();
}

/**
 * Closes the desktop as the page is left. Chromium keeps a page the user
 * left for 10 minutes, in case they come Back, with its socket open, which
 * would keep the desktop awake.
 */
function leave() {
  left = true;
  rfb?.disconnect();
}

/** Opens the desktop again, as after a drop, once Back brings the page back. */
function back(event: PageTransitionEvent) {
  if (event.persisted) onclose(channel, "dropped");
}
</script>

<svelte:window
  onblur={() => clipboard?.blur()}
  onpagehide={leave}
  onpageshow={back}
/>
<svelte:document onpaste={paste} onvisibilitychange={holdWhileHidden} />

<div class="viewer">
  <div class="bar">
    {#if notice}<p class="paste-notice small" role="status">{notice}</p>{/if}
    <div class="controls">
      {#if sound?.available}
        <button type="button" class="secondary small" onclick={() => sound?.toggle()}
          >{sound.muted ? "Unmute" : "Mute"}</button
        >
      {/if}
      <button type="button" class="secondary small" onclick={close}>Close</button>
    </div>
  </div>
  <div class="screen" bind:this={screen}></div>
  <div class="deadline"><SleepNotice {sleepsAt} /></div>
  {#if warning !== null}
    <div class="idle">
      <!-- Announced as it comes, not at every tick of its count. -->
      <p class="notice" role="alert">
        Still there? Your desktop goes to sleep in
        <span aria-live="off">{countdown(warning)}</span>. Move the pointer or
        press a key to keep it awake.
      </p>
    </div>
  {/if}
</div>

<style>
  .viewer {
    position: fixed;
    inset: 0;
    z-index: 10;
    display: flex;
    flex-direction: column;
    background: #000;
  }

  .screen {
    flex: 1;
    min-height: 0;
  }

  .deadline :global(.notice) {
    margin: 0;
    border-radius: 0;
    text-align: center;
  }

  /* Its height is the buttons', so that a notice doesn't resize the desktop. */
  .bar {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.25rem 0.5rem;
    border-bottom: 1px solid var(--border);
    background: var(--lx-background);
  }

  .paste-notice {
    min-width: 0;
    margin: 0;
    padding: 0 0.5rem;
    border-radius: 6px;
    background: var(--lx-warning-background);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .controls {
    display: flex;
    gap: 0.5rem;
    margin-left: auto;
  }

  /* Over the whole viewer, so that it can't be missed. */
  .idle {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 1rem;
    background: rgb(0 0 0 / 0.6);
  }

  .idle .notice {
    max-width: 28rem;
    margin: 0;
    font-size: 1.25rem;
    text-align: center;
  }
</style>
