/** Drawing a QR code from the core's modules (`qrCode`). */

import type { QrCode } from "../../wasm/lexe_bot_wasm.js";

/** The margin a scanner needs around the modules, in modules. */
export const QUIET_ZONE = 4;

/**
 * An SVG path of `code`'s dark modules, a rectangle for each run of them
 * along a row, inside a quiet zone: a square `code.size + 2 * QUIET_ZONE`
 * modules a side.
 */
export function qrPath({ size, dark }: QrCode): string {
  let path = "";
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (!dark[y * size + x]) continue;
      const start = x;
      while (x + 1 < size && dark[y * size + x + 1]) x++;
      const run = x - start + 1;
      path += `M${start + QUIET_ZONE} ${y + QUIET_ZONE}h${run}v1h-${run}z`;
    }
  }
  return path;
}
