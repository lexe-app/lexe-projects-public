/**
 * A page the agent made, in the frame page (`public/frame.html`): handing the
 * page over, and what the client takes from the frame. The frame runs its own
 * scripts alone, but a page could still find a way to post, so the client
 * takes only the messages below, at a bounded rate.
 */

import { shortName } from "../chat/fileName";
import { safeUrl } from "../chat/markdown";

/**
 * What the frame may tell the client: a link clicked, Escape, or how many of
 * the page's own scripts it removed.
 */
export type FrameMessage =
  | { kind: "link"; url: string }
  | { kind: "escape" }
  | { kind: "scripts"; count: number };

/** The longest link address the frame may report. */
export const MAX_LINK = 2048;

/** The most messages a second the client takes from the frame. */
const MAX_TOLD = 5;

/** The longest file name that shows for a page, in characters. */
const LONGEST_NAME = 60;

/**
 * `data`, as the frame posted it, if it is a message the client takes. A
 * link must pass a reply's link check and leave this site, whose pages could
 * act on their address.
 */
export function frameMessage(data: unknown): FrameMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { kind, url, count } = data as Record<string, unknown>;
  if (kind === "escape") return { kind };
  if (kind === "scripts") {
    const counted = Number.isSafeInteger(count) && (count as number) >= 0;
    return counted ? { kind, count: count as number } : null;
  }
  if (kind !== "link") return null;
  const safe = safeUrl(url);
  if (!safe || safe.length > MAX_LINK) return null;
  const { protocol, hostname } = new URL(safe);
  return protocol !== "mailto:" && ours(hostname) ? null : { kind, url: safe };
}

/**
 * Whether `host` is this site's, under any scheme or port. The client knows
 * only its own host, but the site's other hosts share its last two labels
 * (`lexe.bot`, `app.lexe.bot`), so every host under those is the site's. An
 * IP address or a one-label host, as in development, is the site alone.
 */
function ours(host: string): boolean {
  const here = bare(location.hostname);
  const site = /^\[|^[\d.]+$|^[^.]*$/.test(here)
    ? here
    : here.split(".").slice(-2).join(".");
  const there = bare(host);
  return there === site || there.endsWith(`.${site}`);
}

/** `host` without the dots that may end it, which name the same host. */
function bare(host: string): string {
  return host.toLowerCase().replace(/\.+$/, "");
}

/**
 * File name `name` as the client shows it, after its own word "Page": no
 * control or format characters, which could hide or reorder the text around
 * it, and cut if long.
 */
export function pageName(name: string): string {
  const shown = name.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, "");
  return shortName(shown, LONGEST_NAME);
}

/** Takes `MAX_TOLD` messages a second at most; drops the rest. */
export class Flood {
  #taken: number[] = [];

  /** Whether to take a message at `now` (ms). */
  allows(now: number): boolean {
    this.#taken = this.#taken.filter((at) => now - at < 1000);
    if (this.#taken.length >= MAX_TOLD) return false;
    this.#taken.push(now);
    return true;
  }
}

/**
 * Hands `frame` the page `text`, once, when the frame page says from an
 * opaque origin that it is ready. On opening, focuses it so that the page's
 * keys work at once, and gives `told` each message from the frame that the
 * client takes, a count of scripts once. Gives what stops listening.
 */
export function handOver(
  frame: HTMLIFrameElement,
  text: string,
  told: (message: FrameMessage) => void,
  opening = true,
): () => void {
  const flood = new Flood();
  let handed = false;
  let counted = false;
  const listen = (e: MessageEvent) => {
    // The frame's window, whichever document it holds.
    const window = frame.contentWindow;
    if (!window || e.source !== window) return;
    if (handed) {
      const message = flood.allows(performance.now()) && frameMessage(e.data);
      if (!message || (message.kind === "scripts" && counted)) return;
      counted ||= message.kind === "scripts";
      told(message);
      return;
    }
    // A frame without its sandbox would have this site's origin.
    if (
      e.origin !== "null" ||
      (e.data as { kind?: unknown })?.kind !== "ready"
    ) {
      return;
    }
    handed = true;
    window.postMessage(text, "*");
    // The person may already be writing a follow-up.
    if (opening && frame.closest("dialog")?.contains(document.activeElement))
      frame.focus();
  };
  addEventListener("message", listen);
  return () => removeEventListener("message", listen);
}
