<!--
  A bot's ghost, `size` px square, in its color for the theme. A color this
  version doesn't know draws in the muted grey, and a shape it doesn't know
  as lexe.bot's own ghost. Decoration: the bot's name beside it is the label.
-->
<script lang="ts">
import type { GhostColor, GhostShape } from "../../wasm/lexe_bot_wasm.js";
import { GHOST_BOX, GHOST_PATHS, MARK_BOX } from "./ghosts";
import { MARK_PATH } from "./mark";

let {
  color,
  shape,
  size,
}: {
  color: GhostColor | null;
  shape: GhostShape | null;
  size: number;
} = $props();
</script>

<svg
  aria-hidden="true"
  width={size}
  height={size}
  viewBox={shape ? GHOST_BOX : MARK_BOX}
  fill="currentColor"
  style:color={color ? `var(--ghost-${color})` : "var(--text-muted)"}
>
  <path d={shape ? GHOST_PATHS[shape] : MARK_PATH} />
</svg>

<style>
  svg {
    flex: none;
    display: block;
  }
</style>
