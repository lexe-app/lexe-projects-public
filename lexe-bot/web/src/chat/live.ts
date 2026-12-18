/**
 * The live view of a chat's tab in its home's browser: how the person's
 * pointer, wheel, keys and fingers map to the page. `LiveView.svelte` draws
 * it.
 */

import type {
  CreditsView,
  HomeView,
  LiveButton,
  LiveInput,
  LiveKeyAct,
  LivePointerAct,
  LiveView,
} from "../../wasm/lexe_bot_wasm.js";
import { tryingAgain, wakeRefused } from "../main/homes";

/** The client's view of a tab, as the dialog uses it. */
export type Live = Pick<
  LiveView,
  | "next"
  | "takeControl"
  | "giveBack"
  | "input"
  | "setHidden"
  | "goOn"
  | "resize"
  | "close"
  | "free"
>;

/** The keys that return the focus from the page to the view's head. */
export const LEAVE_KEYS = "Ctrl+Alt+Esc";

/** The most the view zooms its frame. */
export const MAX_ZOOM = 4;

/** How far a finger moves before a touch is a drag, not a tap, in pixels. */
export const TAP_SLOP = 8;

/** A wheel's line, in CSS pixels, as browsers scroll one. */
const LINE_PX = 16;

/** The longest and farthest apart two presses count as clicks in a row. */
const CLICKS_MS = 500;
const CLICKS_PX = 4;

/** A point, in CSS pixels. */
export interface Point {
  x: number;
  y: number;
}

/** A width and height, in CSS pixels. */
export interface Size {
  width: number;
  height: number;
}

/**
 * The view's own zoom of its frame, which the page never sees: the scale,
 * at least 1, and where the frame's top-left corner sits in the box.
 */
export interface Zoom {
  scale: number;
  x: number;
  y: number;
}

export const NO_ZOOM: Zoom = { scale: 1, x: 0, y: 0 };

/** Two fingers: the point between them, and how far apart they are. */
export interface Pinch {
  mid: Point;
  apart: number;
}

/** A press, for counting clicks in a row. */
export interface Press {
  at: number;
  point: Point;
  button: LiveButton;
  clicks: number;
}

/**
 * The point of the page's `viewport` under client point (`x`, `y`) of a
 * frame drawn in `rect`, zoomed or not, kept inside the viewport.
 */
export function pagePoint(
  rect: { left: number; top: number; width: number; height: number },
  viewport: Size,
  x: number,
  y: number,
): Point {
  const scale = (at: number, start: number, length: number, page: number) => {
    const point = Math.floor(((at - start) / length) * page);
    return Math.min(Math.max(point, 0), page - 1);
  };
  return {
    x: scale(x, rect.left, rect.width, viewport.width),
    y: scale(y, rect.top, rect.height, viewport.height),
  };
}

/** A mouse button by its DOM number, or null for a button beyond these. */
export function liveButton(button: number): LiveButton | null {
  return (["left", "middle", "right"] as const)[button] ?? null;
}

/**
 * A press of `button` at `point` at time `at`, counting it as one more click
 * in a row if it follows `last` closely enough, as a double click does.
 */
export function press(
  last: Press | null,
  at: number,
  point: Point,
  button: LiveButton,
): Press {
  const near =
    last !== null &&
    last.button === button &&
    at - last.at <= CLICKS_MS &&
    Math.abs(point.x - last.point.x) <= CLICKS_PX &&
    Math.abs(point.y - last.point.y) <= CLICKS_PX;
  return { at, point, button, clicks: near ? last.clicks + 1 : 1 };
}

/** The pointer's `act` at `point` with `button`. */
export function pointerAt(
  act: LivePointerAct,
  point: Point,
  button: LiveButton,
  clicks: number,
): LiveInput {
  return { kind: "pointer", act, ...point, button, clicks };
}

/** The events of a tap at `point`: a click there with the left button. */
export function tap(point: Point): LiveInput[] {
  return (["move", "down", "up"] as const).map((act) =>
    pointerAt(act, point, "left", 1),
  );
}

/**
 * A wheel's turn in CSS pixels: of lines as browsers scroll them, and of
 * pages of `pageHeight`.
 */
export function wheelDelta(
  e: { deltaX: number; deltaY: number; deltaMode: number },
  pageHeight: number,
): Point {
  const unit = [1, LINE_PX, pageHeight][e.deltaMode] ?? 1;
  return { x: Math.round(e.deltaX * unit), y: Math.round(e.deltaY * unit) };
}

/**
 * The page's key event of `e`, or null for one it doesn't get: a key that an
 * input method or a phone's keyboard is still working on, whose text comes
 * when it is done.
 */
export function keyInput(e: KeyboardEvent, act: LiveKeyAct): LiveInput | null {
  if (e.isComposing || e.key === "Process" || e.key === "Unidentified") {
    return null;
  }
  return {
    kind: "key",
    act,
    key: e.key,
    code: e.code,
    ctrl: e.ctrlKey,
    shift: e.shiftKey,
    alt: e.altKey,
    meta: e.metaKey,
  };
}

/** Whether `e` presses `LEAVE_KEYS`. */
export function leaves(e: KeyboardEvent): boolean {
  return e.key === "Escape" && e.ctrlKey && e.altKey;
}

/**
 * Whether `e` is the device's paste: its key stays here, and the paste event
 * that follows brings its text.
 */
export function pastes(e: KeyboardEvent): boolean {
  return (e.ctrlKey || e.metaKey) && !e.altKey && e.code === "KeyV";
}

/**
 * The keys that a phone's keyboard gives as a change of its text, `input`'s
 * `inputType`, as the page's key events, else null.
 */
export function inputKeys(inputType: string): LiveInput[] | null {
  const key = {
    deleteContentBackward: "Backspace",
    insertLineBreak: "Enter",
    insertParagraph: "Enter",
  }[inputType];
  if (!key) return null;
  const event = (act: LiveKeyAct) =>
    ({
      kind: "key",
      act,
      key,
      code: key,
      ctrl: false,
      shift: false,
      alt: false,
      meta: false,
    }) as const;
  return [event("down"), event("up")];
}

/**
 * The zoom once two fingers moved from `from` to `to`, starting at `start`,
 * in a box of `box`: the frame grows as the fingers part, up to `MAX_ZOOM`,
 * and the point under them moves with them; the frame always covers the box.
 * One finger that moves is a pinch whose fingers stay as far apart.
 */
export function pinched(start: Zoom, from: Pinch, to: Pinch, box: Size): Zoom {
  const grown = start.scale * (from.apart > 0 ? to.apart / from.apart : 1);
  const scale = Math.min(Math.max(grown, 1), MAX_ZOOM);
  const shift = (mid: number, was: number, from: number, length: number) => {
    const under = (from - was) / start.scale;
    const at = mid - under * scale;
    return Math.min(Math.max(at, length - length * scale), 0);
  };
  return {
    scale,
    x: shift(to.mid.x, start.x, from.mid.x, box.width),
    y: shift(to.mid.y, start.y, from.mid.y, box.height),
  };
}

/** Where two fingers at `a` and `b` are, as a pinch. */
export function pinch(a: Point, b: Point): Pinch {
  return {
    mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
    apart: Math.hypot(a.x - b.x, a.y - b.y),
  };
}

/**
 * What the view waits for before its first frame, in words, with the
 * account's `credits`: `home` to wake or come back, else the browser to open.
 */
export function waitWords(
  home: HomeView | undefined,
  credits: CreditsView | null,
): string {
  const name = home?.name;
  switch (home?.state.kind) {
    case "asleep":
      if (wakeRefused(home, credits)) {
        return `${name} is asleep. ${credits?.why_out_message ?? ""}`.trim();
      }
      return `${name} is waking. The browser shows once ${name} is awake.`;
    case "waking":
      return `${name} is waking. The browser shows once ${name} is awake.`;
    case "connecting":
      return `Connecting to ${name}…`;
    case "unreachable":
      return tryingAgain(home.state.error);
    case "offline":
      return `${name} is offline. The browser shows once ${name} is back.`;
    default:
      return "Opening the browser…";
  }
}
