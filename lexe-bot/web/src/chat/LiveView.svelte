<script lang="ts">
import { onMount } from "svelte";
import type {
  ErrorView,
  LiveInput,
  LiveViewEvent,
  LiveViewState,
} from "../../wasm/lexe_bot_wasm.js";
import { connected, onChatGone, views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import {
  inputKeys,
  keyInput,
  LEAVE_KEYS,
  type Live,
  leaves,
  liveButton,
  NO_ZOOM,
  type Pinch,
  type Point,
  type Press,
  pagePoint,
  pastes,
  pinch,
  pinched,
  pointerAt,
  press,
  type Size,
  TAP_SLOP,
  tap,
  waitWords,
  wheelDelta,
  type Zoom,
} from "./live";

/**
 * The live view of chat `chat`'s tab on home `home`: a dialog over the chat,
 * the whole window when it is narrow, that opens on mount and calls `onclose`
 * once closed. It takes the tab's control once the tab shows if `control`.
 * Escape, Close and Back close it, which gives back the control.
 *
 * In control, the mouse and the keys go to the page; by touch, a tap clicks
 * and one finger scrolls. Two fingers zoom the frame here and send nothing,
 * and watching, one finger moves the zoomed frame.
 */
let {
  chat,
  home,
  control = false,
  open = async (chat, maxWidth) => (await connected()).liveView(chat, maxWidth),
  onclose,
}: {
  chat: string;
  home: string;
  control?: boolean;
  /** Opens the client's view of the tab. */
  open?: (chat: string, maxWidth: number) => Promise<Live>;
  onclose: () => void;
} = $props();

let dialog: HTMLDialogElement;
let controlButton = $state<HTMLButtonElement>();
let goOnButton = $state<HTMLButtonElement>();
let stage = $state<HTMLElement>();
let picture = $state<HTMLImageElement>();
let keys = $state<HTMLTextAreaElement>();

let view: Live | null = null;
let ended = false;
/** The tab as last told, and its last frame, drawn from a blob's URL. */
let tab = $state<LiveViewState | null>(null);
let frame = $state<{ src: string; width: number; height: number } | null>(
  null,
);
/** The home's words once the view closed. */
let closed = $state<string | null>(null);
let paused = $state(false);
/** A take or give back waits for the home. */
let busy = $state(false);
let refused = $state<string | null>(null);
let stageSize = $state<Size>({ width: 0, height: 0 });
let zoom = $state<Zoom>(NO_ZOOM);
/** The page has the keys. */
let typing = false;
/** The tab showed, so the control asked for on opening was taken. */
let shown = false;

/** The keys down on the page, by code, to let go of when it loses them. */
const held = new Map<string, LiveInput>();
/** The mouse button down on the page, and the last press, for its clicks. */
let pressed: Press | null = null;
let lastPress: Press | null = null;
/** The fingers on the frame, and the touch they make. */
const fingers = new Map<number, Point>();
let touch: {
  start: Point;
  last: Point;
  zoom: Zoom;
  from: Pinch | null;
  moved: boolean;
} | null = null;

const mine = $derived(tab?.control === "mine");
const doing = $derived(
  mine
    ? "You have control"
    : tab?.control === "other"
      ? "Another device has control"
      : "Watching",
);
const homeView = $derived(views.homes.find((h) => h.id === home));
/** The view's zoom, as the frame's CSS transform. */
const transform = $derived(
  `translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.scale})`,
);
/** The frame's size on the screen: its shape, as large as fits. */
const fit = $derived.by((): Size | null => {
  if (!frame) return null;
  const scale = Math.min(
    stageSize.width / frame.width,
    stageSize.height / frame.height,
  );
  return { width: frame.width * scale, height: frame.height * scale };
});

onMount(() => {
  dialog.showModal();
  void run();
  return end;
});

// A lock or a sign-out puts its form in the page's place, so the view closes
// with the page instead of standing over the form.
$effect(() => {
  if (views.session?.kind !== "ready") dialog.close();
});

// A chat's end, or its deletion, takes its tab away.
onMount(() => onChatGone((gone) => gone === chat && dialog.close()));

$effect(() => {
  if (!stage) return;
  const box = stage;
  const resized = new ResizeObserver(() => {
    stageSize = { width: box.clientWidth, height: box.clientHeight };
    view?.resize(maxWidth());
  });
  resized.observe(box);
  return () => resized.disconnect();
});

/** Opens the view, then shows what it tells until it closes. */
async function run() {
  let opened: Live;
  try {
    opened = await open(chat, maxWidth());
  } catch (e) {
    closed = (e as ErrorView).message;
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
    const event = await view.next();
    if (ended || !(await show(event))) return;
  }
}

/** Shows `event`; false once the view closed, which leaves only its words. */
async function show(event: LiveViewEvent): Promise<boolean> {
  switch (event.kind) {
    case "frame":
      await draw(event.data, event.width, event.height);
      told(event.view);
      return true;
    case "state":
      told(event.view);
      return true;
    case "paused":
      paused = true;
      return true;
    case "closed":
      closed = event.why;
      tab = null;
      dropFrame();
      return false;
  }
}

/**
 * Draws the frame of `data`, the page's viewport `width` by `height`, once
 * decoded, so that none flashes; then lets go of the last.
 */
async function draw(
  data: Uint8Array<ArrayBuffer>,
  width: number,
  height: number,
) {
  const src = URL.createObjectURL(new Blob([data], { type: "image/jpeg" }));
  const decoding = new Image();
  decoding.src = src;
  await decoding.decode().catch(() => {});
  if (ended) return URL.revokeObjectURL(src);
  dropFrame();
  frame = { src, width, height };
}

function dropFrame() {
  if (frame) URL.revokeObjectURL(frame.src);
  frame = null;
}

function told(state: LiveViewState) {
  tab = state;
  if (control && !shown && state.control !== "mine") take(true);
  shown = true;
}

/** Takes the tab's control, or gives it back; says a refusal. */
async function take(take: boolean) {
  if (!view || busy) return;
  busy = true;
  refused = null;
  try {
    await (take ? view.takeControl() : view.giveBack());
    // A keyboard's person types to the page next; a phone's taps first.
    if (take && !matchMedia("(pointer: coarse)").matches) keys?.focus();
  } catch (e) {
    refused = (e as ErrorView).message;
  } finally {
    busy = false;
  }
}

function goOn() {
  paused = false;
  view?.goOn();
}

// A pause takes the frame and the control away, so its way on takes the
// focus.
$effect(() => goOnButton?.focus());

/** Closes the view and lets go of its frame, once. */
function end() {
  if (ended) return;
  ended = true;
  view?.close();
  view?.free();
  dropFrame();
}

/** The widest frame worth asking for, in the screen's pixels. */
function maxWidth(): number {
  const width = stage?.clientWidth || window.innerWidth;
  return Math.round(width * devicePixelRatio);
}

/**
 * Hands the view `events` in control. Watching, it hands none: the view
 * still counts the person as there.
 */
function send(events: LiveInput[]) {
  view?.input(mine ? events : []);
}

/** The page's point under client point (`x`, `y`). */
function at(x: number, y: number): Point {
  return pagePoint(picture!.getBoundingClientRect(), frame!, x, y);
}

// --- The mouse and the pen --- //

function pointerDown(e: PointerEvent) {
  if (e.pointerType === "touch") return touchDown(e);
  const button = liveButton(e.button);
  if (!button || !frame) return;
  e.preventDefault();
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  keys?.focus();
  lastPress = press(lastPress, e.timeStamp, at(e.clientX, e.clientY), button);
  pressed = lastPress;
  send([pointerAt("down", lastPress.point, button, lastPress.clicks)]);
}

function pointerMove(e: PointerEvent) {
  if (e.pointerType === "touch") return touchMove(e);
  if (!frame) return;
  const button = pressed?.button ?? "left";
  send([pointerAt("move", at(e.clientX, e.clientY), button, 0)]);
}

function pointerUp(e: PointerEvent) {
  if (e.pointerType === "touch") return touchUp(e, e.type === "pointerup");
  if (!pressed || !frame) return;
  const { button, clicks } = pressed;
  pressed = null;
  send([pointerAt("up", at(e.clientX, e.clientY), button, clicks)]);
}

function wheel(e: WheelEvent) {
  if (!frame) return;
  e.preventDefault();
  const delta = wheelDelta(e, frame.height);
  const point = at(e.clientX, e.clientY);
  send([{ kind: "wheel", ...point, dx: delta.x, dy: delta.y }]);
}

// --- Fingers --- //

function touchDown(e: PointerEvent) {
  if (!frame) return;
  const point = { x: e.clientX, y: e.clientY };
  fingers.set(e.pointerId, point);
  send([]);
  if (fingers.size === 1) {
    touch = { start: point, last: point, zoom, from: null, moved: false };
  } else if (touch && fingers.size === 2) {
    const [a, b] = fingers.values();
    touch = { ...touch, zoom, from: pinch(a, b), moved: true };
  }
}

function touchMove(e: PointerEvent) {
  if (!touch || !fingers.has(e.pointerId) || !fit) return;
  const point = { x: e.clientX, y: e.clientY };
  fingers.set(e.pointerId, point);
  if (touch.from) {
    if (fingers.size < 2) return;
    const [a, b] = fingers.values();
    zoom = pinched(touch.zoom, touch.from, pinch(a, b), fit);
    return;
  }
  const far = Math.hypot(point.x - touch.start.x, point.y - touch.start.y);
  touch.moved ||= far > TAP_SLOP;
  if (!touch.moved) return;
  if (mine) {
    // The page scrolls under the finger, at the frame's scale.
    const scale = frame!.width / picture!.getBoundingClientRect().width;
    const dx = Math.round((touch.last.x - point.x) * scale);
    const dy = Math.round((touch.last.y - point.y) * scale);
    send([{ kind: "wheel", ...at(touch.start.x, touch.start.y), dx, dy }]);
  } else {
    const from = { mid: touch.start, apart: 1 };
    zoom = pinched(touch.zoom, from, { mid: point, apart: 1 }, fit);
  }
  touch.last = point;
}

function touchUp(e: PointerEvent, lifted: boolean) {
  if (!fingers.delete(e.pointerId) || fingers.size > 0) return;
  if (lifted && touch && !touch.moved && mine) {
    send(tap(at(e.clientX, e.clientY)));
  }
  touch = null;
}

// --- Keys --- //

function keyDown(e: KeyboardEvent) {
  if (leaves(e)) {
    e.preventDefault();
    controlButton?.focus();
    return;
  }
  if (pastes(e)) return;
  const input = keyInput(e, "down");
  if (!input) return;
  e.preventDefault();
  held.set(e.code, input);
  send([input]);
}

function keyUp(e: KeyboardEvent) {
  const input = keyInput(e, "up");
  if (!input || !held.delete(e.code)) return;
  e.preventDefault();
  send([input]);
}

/** Lets go of the keys held, as the page loses them. */
function letGo() {
  typing = false;
  const ups = [...held.values()].map((down) => ({ ...down, act: "up" }));
  held.clear();
  send(ups as LiveInput[]);
}

/** A paste goes as text, from the paste itself: no clipboard is read. */
function paste(e: ClipboardEvent) {
  e.preventDefault();
  const text = e.clipboardData?.getData("text/plain");
  if (text) send([{ kind: "text", text }]);
}

/** A phone's keyboard's text, and its backspace and enter as keys. */
function beforeInput(e: InputEvent) {
  if (e.isComposing) return;
  const keyed = inputKeys(e.inputType);
  const text = e.inputType.startsWith("insert") ? e.data : null;
  if (!keyed && !text) return;
  e.preventDefault();
  send(keyed ?? [{ kind: "text", text: text! }]);
}

/** An input method's finished text. */
function composed(e: CompositionEvent) {
  if (e.data) send([{ kind: "text", text: e.data }]);
  if (keys) keys.value = "";
}
</script>

<svelte:window onpopstate={() => dialog.close()} />
<svelte:document onvisibilitychange={() => view?.setHidden(document.hidden)} />

<dialog
  bind:this={dialog}
  class="live"
  aria-label="Your agent's browser"
  oncancel={(e) => typing && e.preventDefault()}
  onclose={() => {
    end();
    onclose();
  }}
>
  <header>
    <div class="page">
      <p class="title">{tab?.title || "Your agent's browser"}</p>
      {#if tab?.host}<p class="host">{tab.host}</p>{/if}
    </div>
    <p class="doing" role="status">
      <Icon name={mine ? "pointer" : "eye"} size={14} />
      {paused ? "Paused" : closed !== null ? "Closed" : doing}
    </p>
    <div class="buttons">
      {#if mine}
        <button
          type="button"
          class="secondary sm"
          onclick={() => keys?.focus()}
        >
          <Icon name="keyboard" size={14} /> Keyboard
        </button>
      {/if}
      <button
        bind:this={controlButton}
        type="button"
        class="sm"
        disabled={busy || !tab || paused || closed !== null}
        onclick={() => take(!mine)}
      >
        {mine ? "Give back control" : "Take control"}
      </button>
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
  {#if refused}<p class="line bad" role="alert">{refused}</p>{/if}
  {#if tab?.waiting && closed === null}
    <p class="line">Your agent is waiting for you to give back the browser.</p>
  {/if}
  {#if mine}
    <p class="line hint">
      What you type goes to the page. Press <kbd>{LEAVE_KEYS}</kbd> to come
      back here.
    </p>
  {/if}

  <div class="stage" bind:this={stage}>
    {#if closed !== null}
      <div class="callout" role="note">
        <Icon name="alert" size={16} />
        <p>{closed}</p>
      </div>
    {:else if paused}
      <div class="paused">
        <p>Paused</p>
        <button
          bind:this={goOnButton}
          type="button"
          class="secondary"
          onclick={goOn}
        >
          <Icon name="play" size={14} /> Resume
        </button>
      </div>
    {:else if !frame || !fit}
      <p class="wait" aria-busy="true">
        <Spinner size={16} />
        {waitWords(homeView, views.credits)}
      </p>
    {:else}
      <!-- The page takes the mouse and fingers; the keys come through the
      text box below, which the page's own controls stand in for. -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <!-- biome-ignore lint/a11y/noStaticElementInteractions: as above. -->
      <div
        class={["frame", mine && "mine"]}
        style:width="{fit.width}px"
        style:height="{fit.height}px"
        onpointerdown={pointerDown}
        onpointermove={pointerMove}
        onpointerup={pointerUp}
        onpointercancel={pointerUp}
        onwheel={wheel}
        oncontextmenu={(e) => mine && e.preventDefault()}
      >
        <img
          bind:this={picture}
          src={frame.src}
          alt="The page in your agent's browser"
          draggable="false"
          style:transform
        />
      </div>
      {#if mine}
        <textarea
          bind:this={keys}
          class="keys"
          aria-label="Type to the page"
          autocapitalize="off"
          autocomplete="off"
          spellcheck="false"
          onfocus={() => (typing = true)}
          onblur={letGo}
          onkeydown={keyDown}
          onkeyup={keyUp}
          onpaste={paste}
          onbeforeinput={beforeInput}
          oncompositionend={composed}
        ></textarea>
      {/if}
    {/if}
  </div>
</dialog>

<style>
  .live {
    width: calc(100vw - 2rem);
    max-width: none;
    height: calc(100dvh - 2rem);
    max-height: none;
    overflow: hidden;
  }

  .live[open] {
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

  .page {
    flex: 1;
    min-width: 0;
  }

  .page p {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title {
    color: var(--text-strong);
    font-weight: var(--fw-strong);
  }

  .host,
  .doing {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .doing {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    margin: 0;
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }

  .line {
    margin: 0;
    padding: var(--space-2) var(--space-4);
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-sm);
  }

  .line.bad {
    color: var(--bad);
  }

  .hint {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .stage {
    position: relative;
    display: grid;
    flex: 1;
    place-items: center;
    min-height: 0;
    overflow: hidden;
    background: var(--bg-sidebar);
  }

  .frame {
    overflow: hidden;
    touch-action: none;
    user-select: none;
  }

  .frame.mine {
    cursor: default;
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
    transform-origin: 0 0;
  }

  /* The keys' focus, out of sight: a tap on it would raise a phone's
   * keyboard, which the Keyboard button does instead. */
  .keys {
    position: absolute;
    bottom: 0;
    left: 0;
    width: 1px;
    height: 1px;
    padding: 0;
    border: 0;
    opacity: 0;
    resize: none;
    pointer-events: none;
  }

  .wait,
  .paused {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    align-items: center;
    margin: 0;
    padding: var(--space-6);
    color: var(--text-muted);
    text-align: center;
  }

  .paused p {
    margin: 0;
    color: var(--text-strong);
    font-weight: var(--fw-strong);
  }

  .callout {
    margin: var(--space-6);
  }

  @media (max-width: 639px) {
    .live {
      width: 100vw;
      height: 100dvh;
      border: 0;
      border-radius: 0;
    }
  }

  /* A phone has no Escape key to leave the page by. */
  @media (pointer: coarse) {
    .hint {
      display: none;
    }
  }
</style>
