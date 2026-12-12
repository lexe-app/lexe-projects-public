import RFB from "@novnc/novnc";
import type { DesktopChannel } from "./channel";

/** What the dialog uses of noVNC's `RFB`, which tests stand in for. */
export interface Screen extends EventTarget {
  viewOnly: boolean;
  focus(): void;
  disconnect(): void;
}

/**
 * The JPEG quality asked for, 0 to 9, as lexe.cloud's own viewer asks: a
 * moving screen sends far less than at noVNC's 6, and a part that stops
 * changing is sent again near-lossless.
 */
const QUALITY_LEVEL = 2;

/** Shows the screen behind `channel` in `target`, scaled to fit. */
export function showScreen(
  target: HTMLElement,
  channel: DesktopChannel,
): Screen {
  const rfb = new RFB(target, channel, { shared: true });
  rfb.scaleViewport = true;
  // The agent's browser is a window on this display: resizing the display
  // would change the agent's page.
  rfb.resizeSession = false;
  rfb.qualityLevel = QUALITY_LEVEL;
  return rfb;
}
