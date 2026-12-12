/** The part of noVNC's `RFB` the desktop page uses. */
declare module "@novnc/novnc" {
  export default class RFB extends EventTarget {
    /**
     * Connects to the VNC server behind `channel`, which may be anything
     * with a WebSocket's interface, and shows it in `target`.
     */
    constructor(
      target: HTMLElement,
      channel: object,
      options?: { shared?: boolean },
    );
    /** Scale the remote screen to fit `target`. */
    scaleViewport: boolean;
    /** Ask the server to resize its screen to `target`. */
    resizeSession: boolean;
    /** Ask the server for this JPEG quality, 0 to 9; noVNC's is 6. */
    qualityLevel: number;
    focus(): void;
    disconnect(): void;
    /** Offers the desktop `text` as the clipboard. */
    clipboardPasteFrom(text: string): void;
    /** Sends a key event: X keysym `keysym` on the physical key `code`. */
    sendKey(keysym: number, code: string, down?: boolean): void;
    /** The desktop copied `detail.text`. */
    addEventListener(
      type: "clipboard",
      listener: (event: CustomEvent<{ text: string }>) => void,
    ): void;
    addEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject | null,
      options?: AddEventListenerOptions | boolean,
    ): void;
  }
}
