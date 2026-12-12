/**
 * The desktop's channel, for noVNC's `RFB`, which takes any object with a
 * WebSocket's interface. Every message on the underlying WebSocket is sealed
 * under the session key, and one that fails to open closes it: the relay in
 * between sees, and can change, nothing but ciphertext.
 */

import { Direction, Opener, Sealer } from "./session";

/** The close code for a message that failed to open. */
export const BAD_FRAME = 4001;

/**
 * What tells the relay that the desktop's user gave input, a text frame
 * outside the seal, which the relay takes (the backend's
 * `relay::INPUT_REPORT`). Nothing else on the socket is text.
 */
const INPUT_REPORT = "input";

export class SealedChannel {
  // noVNC sets these, and requires them to exist beforehand.
  binaryType: BinaryType = "arraybuffer";
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent<ArrayBuffer>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;

  /**
   * When its socket was made, in milliseconds since the epoch: before the
   * relay opens it, which marks the desktop active.
   */
  readonly openedAt = Date.now();
  readonly #socket: WebSocket;
  readonly #sealer: Sealer;
  readonly #opener: Opener;
  /** Seals and sends messages one at a time, in order. */
  #sending: Promise<void> = Promise.resolve();
  /** Opens and delivers messages one at a time, in order. */
  #receiving: Promise<void> = Promise.resolve();
  /** What was opened while paused, in order, for noVNC once it resumes. */
  #held: ArrayBuffer[] | null = null;
  #failed = false;

  /** Seals `socket`'s messages under `key`. */
  constructor(socket: WebSocket, key: CryptoKey) {
    this.#socket = socket;
    this.#sealer = new Sealer(key, Direction.ClientToHost);
    this.#opener = new Opener(key, Direction.HostToClient);
    socket.binaryType = "arraybuffer";
    socket.onopen = (event) => this.onopen?.(event);
    socket.onclose = (event) => this.onclose?.(event);
    socket.onerror = (event) => this.onerror?.(event);
    socket.onmessage = (event) => this.#receive(event.data);
  }

  /** Whether a message failed to open, which closed the channel. */
  get tampered(): boolean {
    return this.#failed;
  }

  get protocol(): string {
    return this.#socket.protocol;
  }

  get readyState(): number {
    return this.#socket.readyState;
  }

  send(data: ArrayBufferLike | ArrayBufferView): void {
    // noVNC reuses its buffer once this returns.
    const payload = ArrayBuffer.isView(data)
      ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength).slice()
      : new Uint8Array(data).slice();
    this.#sending = this.#sending.then(async () => {
      if (this.#failed) return;
      const message = await this.#sealer.seal(payload);
      if (this.#socket.readyState === WebSocket.OPEN) {
        this.#socket.send(message);
      }
    });
  }

  close(code?: number, reason?: string): void {
    this.#socket.close(code, reason);
  }

  /** Tells the relay the desktop's user gave input, if the socket is open. */
  reportInput(): void {
    if (this.#socket.readyState === WebSocket.OPEN) {
      this.#socket.send(INPUT_REPORT);
    }
  }

  /**
   * Holds what the host sends, still opened in order, rather than handing
   * it to noVNC, which then answers none of Xvnc's fences: Xvnc stops
   * sending once what it has in flight, its congestion window, goes
   * unanswered. For a desktop nobody sees.
   */
  pause(): void {
    this.#held ??= [];
  }

  /** Hands noVNC what was held, in order, then what comes after. */
  resume(): void {
    const held = this.#held ?? [];
    this.#held = null;
    for (const payload of held) this.#deliver(payload);
  }

  #receive(data: unknown): void {
    if (!(data instanceof ArrayBuffer)) {
      this.#fail();
      return;
    }
    const message = new Uint8Array(data);
    this.#receiving = this.#receiving.then(async () => {
      if (this.#failed) return;
      let payload: ArrayBuffer;
      try {
        payload = await this.#opener.open(message);
      } catch {
        this.#fail();
        return;
      }
      this.#deliver(payload);
    });
  }

  /** Hands noVNC an opened message, or holds it while paused. */
  #deliver(payload: ArrayBuffer): void {
    if (this.#held) this.#held.push(payload);
    else this.onmessage?.(new MessageEvent("message", { data: payload }));
  }

  /** A message failed to open: nothing more is sent or delivered. */
  #fail(): void {
    this.#failed = true;
    this.#socket.close(BAD_FRAME, "Bad frame");
  }
}
