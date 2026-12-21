<!--
  A bot's ghost to pick: a row of colors and a row of shapes, each shape in
  the color picked. A color or shape no longer offered, or that this version
  doesn't know, stays the bot's until another is picked.
-->
<script lang="ts">
import type { GhostColor, GhostShape } from "../../wasm/lexe_bot_wasm.js";
import BotGhost from "../ui/BotGhost.svelte";
import { COLOR_NAMES, SHAPE_NAMES } from "./bots";

let {
  color,
  shape,
  colors,
  shapes,
  oncolor,
  onshape,
}: {
  color: GhostColor | null;
  shape: GhostShape | null;
  /** The colors offered, in order. */
  colors: GhostColor[];
  /** The shapes offered, in order. */
  shapes: GhostShape[];
  oncolor: (color: GhostColor) => void;
  onshape: (shape: GhostShape) => void;
} = $props();

const id = $props.id();
</script>

<div class="picker">
  <div class="row" role="radiogroup" aria-labelledby="{id}-color">
    <span class="label" id="{id}-color">Color</span>
    <div class="choices">
      {#each colors as option (option)}
        <label class="choice" title={COLOR_NAMES[option]}>
          <input
            type="radio"
            class="sr-only"
            name="{id}-color"
            aria-label={COLOR_NAMES[option]}
            checked={color === option}
            onchange={() => oncolor(option)}
          />
          <span class="swatch" style:background={`var(--ghost-${option})`}
          ></span>
        </label>
      {/each}
    </div>
  </div>
  <div class="row" role="radiogroup" aria-labelledby="{id}-shape">
    <span class="label" id="{id}-shape">Shape</span>
    <div class="choices">
      {#each shapes as option (option)}
        <label class="choice shape" title={SHAPE_NAMES[option]}>
          <input
            type="radio"
            class="sr-only"
            name="{id}-shape"
            aria-label={SHAPE_NAMES[option]}
            checked={shape === option}
            onchange={() => onshape(option)}
          />
          <BotGhost {color} shape={option} size={28} />
        </label>
      {/each}
    </div>
  </div>
</div>

<style>
  .picker {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .row {
    display: flex;
    gap: var(--space-4);
    align-items: center;
  }

  .label {
    width: 3.5rem;
    flex: none;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .choice {
    display: grid;
    place-items: center;
    width: 2.25rem;
    height: 2.25rem;
    border: 2px solid transparent;
    border-radius: 50%;
    cursor: pointer;
  }

  .choice.shape {
    width: 2.75rem;
    height: 2.75rem;
    border-radius: var(--radius);
  }

  .choice:hover {
    background: var(--surface-2);
  }

  .choice:has(input:checked) {
    border-color: var(--text-strong);
  }

  .choice:has(input:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }

  .swatch {
    width: 1.625rem;
    height: 1.625rem;
    border-radius: 50%;
  }

  @media (max-width: 639px) {
    .row {
      flex-direction: column;
      gap: var(--space-2);
      align-items: flex-start;
    }
  }
</style>
