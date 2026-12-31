<script lang="ts">
import type { Snippet } from "svelte";
import { views } from "../lib/views.svelte";
import Routines from "./Routines.svelte";

/** The Routines page: every routine, and the form that adds one. */
let {
  menuButton,
  cloudKey,
}: {
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
  /** The status of Cloud's key for running while the user is away. */
  cloudKey?: Snippet;
} = $props();
</script>

<div class="routines">
  <header class="routines-head">
    {@render menuButton?.()}
    <h1>Routines</h1>
  </header>

  <div class="sections">
    {@render cloudKey?.()}
    <p class="lead">
      A routine runs a prompt on a schedule while you're away, such as a
      morning summary of your notes or a weekly report.
    </p>
    <Routines routines={views.routines} />
  </div>
</div>

<style>
  .routines {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
  }

  .routines-head {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-5);
  }

  .routines-head h1 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    width: 100%;
    max-width: 40rem;
    margin: 0 auto;
    padding: var(--space-4) var(--gutter) var(--space-12);
  }

  .lead {
    color: var(--text-2);
  }
</style>
