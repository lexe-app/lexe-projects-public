/** The part of noVNC's `RFB` the desktop view uses. */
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
    /** Sends no input to the server. */
    viewOnly: boolean;
    /** Scales the remote screen to fit `target`. */
    scaleViewport: boolean;
    /** Asks the server to resize its screen to `target`. */
    resizeSession: boolean;
    /** Asks the server for this JPEG quality, 0 to 9; noVNC's is 6. */
    qualityLevel: number;
    /** Gives the screen the keys. */
    focus(): void;
    disconnect(): void;
  }
}
