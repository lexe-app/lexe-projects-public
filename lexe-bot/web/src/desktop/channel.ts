import type { DesktopView } from "../../wasm/lexe_bot_wasm.js";

/** What the dialog uses of the client's view of a desktop. */
export type Desktop = Pick<
  DesktopView,
  "next" | "send" | "input" | "setHidden" | "setControl" | "close" | "free"
>;

const OPEN = 1;
const CLOSED = 3;

/**
 * The codes a channel closes with: as the person closed it, as the stream
 * dropped, and as a message from the host failed to verify.
 */
export const CLOSE_CODES = {
  closed: 1000,
  dropped: 1006,
  tampered: 4001,
} as const;

/**
 * One open stream of the desktop's screen, as the WebSocket noVNC takes:
 * open from the start, it hands noVNC what the view received, and the view
 * what noVNC sends, until it ends. Each stream the view opens gets its own.
 */
export class DesktopChannel {
  // noVNC attaches only a channel with each of a WebSocket's members here.
  binaryType: BinaryType = "arraybuffer";
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent<ArrayBuffer>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  readonly protocol = "";
  readyState: number = OPEN;
  readonly #send: (data: Uint8Array) => void;

  /** A channel whose sends go to `send`. */
  constructor(send: (data: Uint8Array) => void) {
    this.#send = send;
  }

  /** noVNC sends `data`, unless the channel ended. */
  send(data: ArrayBufferLike | ArrayBufferView): void {
    if (this.readyState !== OPEN) return;
    const bytes = ArrayBuffer.isView(data)
      ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
      : new Uint8Array(data);
    this.#send(bytes);
  }

  /** noVNC closes the channel, as it disconnects. */
  close(): void {
    this.end(CLOSE_CODES.closed);
  }

  /** Hands noVNC `data`, what the stream received, unless it ended. */
  receive(data: Uint8Array<ArrayBuffer>): void {
    if (this.readyState !== OPEN) return;
    const whole = data.byteLength === data.buffer.byteLength;
    const buffer = whole ? data.buffer : data.slice().buffer;
    this.onmessage?.(new MessageEvent("message", { data: buffer }));
  }

  /** Ends the channel with `code`, once: noVNC hears of it after this. */
  end(code: number): void {
    if (this.readyState === CLOSED) return;
    this.readyState = CLOSED;
    const event = new CloseEvent("close", {
      code,
      wasClean: code === CLOSE_CODES.closed,
    });
    queueMicrotask(() => this.onclose?.(event));
  }
}
