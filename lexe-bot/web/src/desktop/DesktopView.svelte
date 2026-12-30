<script lang="ts">
import { onMount } from "svelte";
import type {
  DesktopClosed,
  DesktopStep,
  DesktopViewEvent,
  ErrorView,
} from "../../wasm/lexe_bot_wasm.js";
import { LEAVE_KEYS, leaves } from "../chat/live";
import { demoBuild } from "../lib/demo";
import { followLink } from "../lib/router.svelte";
import { connected, views } from "../lib/views.svelte";
import DemoBar from "../main/DemoBar.svelte";
import { type HomeStatus, noWake, wakeNote } from "../main/homes";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { CLOSE_CODES, type Desktop, DesktopChannel } from "./channel";
import { type Screen, showScreen } from "./screen";

/**
 * The view of home `home`'s desktop: a dialog over the page, the whole
 * window when it is narrow, that opens on mount and calls `onclose` once
 * closed. It opens view only. In control, the pointer and the keys go to
 * the desktop, Escape too, so that only Close and Back close it, and the
 * agent's browser waits. The leave keys alone bring the focus back to the
 * head. Control ends after 2 minutes without input.
 */
let {
  home,
  opener,
  open = async (home) => (await connected()).desktopView(home),
  show = showScreen,
  onclose,
}: {
  home: string;
  /** The control that opened the view, which the focus goes back to. */
  opener?: HTMLElement;
  /** Opens the client's view of the desktop. */
  open?: (home: string) => Promise<Desktop>;
  /** Shows a stream's screen in `target`. */
  show?: (target: HTMLElement, channel: DesktopChannel) => Screen;
  onclose: () => void;
} = $props();

/** The person's input, anywhere in the dialog, which keeps the desktop up. */
const INPUTS = ["keydown", "pointerdown", "pointermove", "touchstart", "wheel"];

/**
 * How long control lasts without input. The home ends control 2 minutes
 * after the last take it hears, and the view repeats the take with its
 * reports of input, which come at most once in 30 s but never ahead of the
 * input. So the home holds for at least 2 minutes past the last input, and
 * the view never shows control that the home has ended.
 */
const CONTROL_LAPSE_MS = 2 * 60_000;

/** What the dialog says on the way to the screen, by step. */
const WAIT_WORDS: Record<Exclude<DesktopStep, "open">, string> = {
  waking: "Waking Cloud…",
  checking: "Checking Cloud's server…",
  connecting: "Connecting to the desktop…",
  reconnecting: "Reconnecting to the desktop…",
};

/** Why the view closed when noVNC stopped the stream itself. */
const UNSHOWN = "The desktop's screen couldn't be shown.";

let dialog: HTMLDialogElement;
let target: HTMLDivElement;
let wakeButton = $state<HTMLButtonElement>();
let controlButton = $state<HTMLButtonElement>();

let view: Desktop | null = null;
let ended = false;
/** The step the view told last: none until it tells one. */
let step = $state<DesktopStep | null>(null);
/** Why the view closed, once it has. */
let closed = $state<{ cause: DesktopClosed; why: string } | null>(null);
/** Why the home can't wake, in its row's words, once the view closed so. */
let stuck = $state<HomeStatus | null>(null);
/** Whether Cloud runs without its computer, which is no fault. */
const bare = $derived(
  closed?.cause === "without_computer" ||
    closed?.cause === "computer_at_next_wake",
);
let controlling = $state(false);
/** In control, the wait for input, which gives control back as it ends. */
let lapse: ReturnType<typeof setTimeout> | undefined;
/** Control lapsed, which the dialog says until the person takes it again. */
let lapsed = $state(false);
/** The open stream's channel, and noVNC's screen over it. */
let stream: { channel: DesktopChannel; screen: Screen } | null = null;

const openedStory = demoBuild ? views.demoPlayback?.index : undefined;
const homeView = $derived(views.homes.find((h) => h.id === home));
/** While the home wakes, what the wake asks of the person. */
const note = $derived(homeView ? wakeNote(homeView) : null);
const doing = $derived(
  closed ? "Closed" : controlling ? "You have control" : "View only",
);

onMount(() => {
  dialog.showModal();
  // The capture sees input before noVNC, which stops what it handles.
  const options = { capture: true, passive: true };
  const input = () => {
    view?.input();
    if (controlling) awaitInput();
  };
  for (const type of INPUTS) dialog.addEventListener(type, input, options);
  // Ahead of noVNC, which would send the leave keys to the desktop.
  const leave = (e: KeyboardEvent) => {
    if (!controlling || !leaves(e)) return;
    e.preventDefault();
    e.stopPropagation();
    // noVNC lets go of the keys it holds down, Ctrl and Alt here, only as
    // it stops taking keys or the window loses the focus.
    if (stream) {
      stream.screen.viewOnly = true;
      stream.screen.viewOnly = false;
    }
    controlButton?.focus();
  };
  dialog.addEventListener("keydown", leave, { capture: true });
  void run();
  return end;
});

// Next can leave this story's desktop open until the player advances.
$effect(() => {
  const story = views.demoPlayback?.index;
  if (openedStory !== undefined && story !== undefined && story !== openedStory) {
    dialog.close();
  }
});

// A desktop that slept offers its wake, which takes the focus.
$effect(() => wakeButton?.focus());

// A lock or a sign-out puts its form in the page's place, so the view closes
// with the page instead of standing over the form.
$effect(() => {
  if (views.session?.kind !== "ready") dialog.close();
});

/** Opens the view, then shows what it tells until it closes. */
async function run() {
  let opened: Desktop;
  try {
    opened = await open(home);
  } catch (e) {
    closed = { cause: "failed", why: (e as ErrorView).message };
    return;
  }
  if (ended) {
    opened.close();
    opened.free();
    return;
  }
  view = opened;
  view.setHidden(document.hidden);
  while (!ended) {
    const event = await opened.next();
    if (ended || !tell(event)) return;
  }
}

/** Shows `event`; false once the view closed. */
function tell(event: DesktopViewEvent): boolean {
  switch (event.kind) {
    case "step":
      letGo(CLOSE_CODES.dropped);
      step = event.step;
      if (step === "open") connect();
      return true;
    case "data":
      stream?.channel.receive(event.data);
      return true;
    case "closed":
      letGo(closeCode(event.cause));
      if (!closed && event.cause === "cannot_wake" && homeView) {
        stuck = noWake(homeView, views.credits);
      }
      closed ??= { cause: event.cause, why: event.why };
      controlling = false;
      lapsed = false;
      clearTimeout(lapse);
      return false;
  }
}

/** Shows the stream that opened, view only unless in control. */
function connect() {
  const channel = new DesktopChannel((data) => view?.send(data));
  const screen = show(target, channel);
  screen.viewOnly = !controlling;
  if (controlling) screen.focus();
  // noVNC ends a stream it can't read, which the view can't show again. By
  // its "disconnect", it has let go of the stream itself.
  screen.addEventListener("disconnect", () => {
    if (stream?.screen !== screen) return;
    stream = null;
    closed = { cause: "failed", why: UNSHOWN };
    view?.close();
  });
  stream = { channel, screen };
}

/** Lets go of the open stream, if one is: its channel ends with `code`. */
function letGo(code: number) {
  if (!stream) return;
  const { channel, screen } = stream;
  stream = null;
  channel.end(code);
  screen.disconnect();
}

function closeCode(cause: DesktopClosed): number {
  switch (cause) {
    case "person":
      return CLOSE_CODES.closed;
    case "tampered":
      return CLOSE_CODES.tampered;
    default:
      return CLOSE_CODES.dropped;
  }
}

/** Takes the control of the desktop if `take`, else gives it up. */
function control(take: boolean) {
  controlling = take;
  lapsed = false;
  view?.setControl(take);
  if (take) awaitInput();
  else clearTimeout(lapse);
  if (!stream) return;
  stream.screen.viewOnly = !take;
  if (take) stream.screen.focus();
}

/** Gives control back once `CONTROL_LAPSE_MS` pass without input. */
function awaitInput() {
  clearTimeout(lapse);
  lapse = setTimeout(() => {
    control(false);
    lapsed = true;
  }, CONTROL_LAPSE_MS);
}

/** Opens the desktop that slept again, which wakes it. */
function wake() {
  view?.free();
  view = null;
  closed = null;
  step = null;
  void run();
}

/** Follows the link to the credit page, which closes the view. */
function seeCredit(e: MouseEvent) {
  if (followLink(e, "/credits")) dialog.close();
}

/** Closes the view and its stream, once. */
function end() {
  if (ended) return;
  ended = true;
  clearTimeout(lapse);
  letGo(CLOSE_CODES.closed);
  view?.close();
  view?.free();
}
</script>

<svelte:window
  onpopstate={() => dialog.close()}
  onpagehide={() => dialog.close()}
/>
<svelte:document onvisibilitychange={() => view?.setHidden(document.hidden)} />

<!-- The head's layout is the same in every state, so that the screen below it
never moves: what a state doesn't show still holds its place. -->
<dialog
  bind:this={dialog}
  class="desktop"
  aria-label="Desktop"
  oncancel={(e) => controlling && e.preventDefault()}
  onclose={() => {
    end();
    // Unless a lock or a sign-out took the page away with it.
    if (opener?.isConnected) opener.focus();
    onclose();
  }}
>
  {#if demoBuild}<DemoBar inDesktop />{/if}
  <header>
    <div class="what">
      <p class="title">Desktop</p>
      {#if homeView}<p class="home">{homeView.name}</p>{/if}
    </div>
    <div class="state">
      <p class="doing" role="status">
        <Icon name={controlling ? "pointer" : "eye"} size={14} />
        <span class="sized" data-widest="You have control">{doing}</span>
      </p>
      <div class="lines">
        <div class:space={!controlling}>
          <p>Your agent's browser waits while you have control.</p>
          <p class="hint">
            What you type goes to the desktop, including Escape.
            <span class="leave">
              Press <kbd>{LEAVE_KEYS}</kbd> to come back here.
            </span>
          </p>
        </div>
        <p class:space={!lapsed}>
          Control ended after 2 minutes without input.
        </p>
      </div>
    </div>
    <div class="buttons">
      <!-- A recording cannot respond to a visitor’s input. -->
      {#if !demoBuild && (controlling || (step === "open" && !closed))}
        <button
          type="button"
          class={["sm", !controlling && "secondary"]}
          bind:this={controlButton}
          onclick={() => control(!controlling)}
        >
          <span class="sized" data-widest="Stop controlling">
            {controlling ? "Stop controlling" : "Take control"}
          </span>
        </button>
      {/if}
      <button
        type="button"
        class="ghost icon sm"
        aria-label="Close"
        onclick={() => dialog.close()}
      >
        <Icon name="x" size={16} />
      </button>
    </div>
  </header>

  <div class="stage">
    <div class="screen" class:view-only={!controlling} bind:this={target}></div>
    {#if closed}
      <div class="over">
        <div class="callout" class:quiet={!!stuck || bare} role="note">
          <Icon name="alert" size={16} />
          <div>
            <p>{closed.why}</p>
            {#if stuck}
              <p class="reason">{stuck.label}</p>
              {#if stuck.detail}<p class="reason">{stuck.detail}</p>{/if}
            {/if}
          </div>
        </div>
        {#if stuck?.action}
          <a class="button secondary" href="/credits" onclick={seeCredit}>
            See your credit
          </a>
        {:else if closed.cause === "without_computer"}
          <a class="button secondary" href="/credits" onclick={seeCredit}>
            See the plan
          </a>
        {:else if closed.cause === "slept"}
          <button
            bind:this={wakeButton}
            type="button"
            class="secondary"
            onclick={wake}
          >
            <Icon name="play" size={14} /> Wake Cloud
          </button>
        {/if}
      </div>
    {:else if step && step !== "open"}
      <p class="over" aria-busy="true">
        <Spinner size={16} />
        {WAIT_WORDS[step]}
        {#if step === "waking" && note}<span class="note">{note}</span>{/if}
      </p>
    {/if}
  </div>
</dialog>

<style>
  .desktop {
    width: calc(100vw - 2rem);
    max-width: none;
    height: calc(100dvh - 2rem);
    max-height: none;
    overflow: hidden;
  }

  .desktop[open] {
    display: flex;
    flex-direction: column;
  }

  header {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--border);
  }

  .what {
    min-width: 0;
  }

  .what p {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title {
    color: var(--text-strong);
    font-weight: var(--fw-strong);
  }

  .home,
  .hint {
    color: var(--text-muted);
  }

  .home,
  .state {
    font-size: var(--fs-xs);
  }

  .state {
    display: flex;
    flex: 1;
    gap: var(--space-4);
    align-items: center;
    padding-left: var(--space-4);
  }

  .state p {
    margin: 0;
  }

  .doing {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    font-weight: var(--fw-label);
    white-space: nowrap;
  }

  /* All in one cell, which is as large as the largest of them. */
  .lines,
  .sized {
    display: grid;
    align-items: center;
  }

  .lines > *,
  .sized::after {
    grid-area: 1 / 1;
  }

  .space {
    visibility: hidden;
  }

  /* As wide as its widest words, whichever it shows. */
  .sized::after {
    height: 0;
    overflow: hidden;
    visibility: hidden;
    content: attr(data-widest);
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }

  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    background: var(--bg-sidebar);
  }

  /* noVNC's screen, scaled to fit. */
  .screen {
    position: absolute;
    inset: 0;
  }

  /* View only, the person's own pointer shows: noVNC hides it, then keeps
     the desktop's on its canvas once control ends. */
  .view-only :global(canvas) {
    /* biome-ignore lint/complexity/noImportantStyles: over noVNC's own. */
    cursor: default !important;
  }

  /* A state, not a fault: the reason and the icon are quiet. */
  .quiet > :global(svg),
  .reason {
    color: var(--text-muted);
  }

  .over {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    align-items: center;
    justify-content: center;
    margin: 0;
    padding: var(--space-6);
    color: var(--text-muted);
    text-align: center;
    background: var(--bg-sidebar);
  }

  .note {
    max-width: 26rem;
    font-size: var(--fs-sm);
  }

  /* A phone has no Escape key to leave the desktop by. */
  @media (pointer: coarse) {
    .leave {
      display: none;
    }
  }

  /* Too narrow for the state and its lines beside the title. A phone's hint is
     shorter, so it fits sooner. */
  @media (max-width: 1023px) and (pointer: fine), (max-width: 799px) {
    .what {
      flex: 1;
    }

    .state {
      flex: 1 0 100%;
      order: 1;
      padding-left: 0;
    }
  }

  @media (max-width: 639px) {
    .state {
      flex-direction: column;
      gap: var(--space-1);
      align-items: start;
    }

    .lines {
      align-items: start;
    }

    .desktop {
      width: 100vw;
      height: 100dvh;
      border: 0;
      border-radius: 0;
    }
  }
</style>
