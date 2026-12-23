<script lang="ts">
import { onMount } from "svelte";
import { views } from "../lib/views.svelte";
import { baseName } from "./files";
import PageView from "./PageView.svelte";
import { pageName } from "./page";

/**
 * The page that the file at `path` on home `home` holds, as a dialog over
 * the app, the whole window when it is narrow, that opens on mount and calls
 * `onclose` once closed. Escape, Close and `close` close it.
 */
let {
  home,
  path,
  onclose,
}: {
  home: string;
  path: string;
  onclose: () => void;
} = $props();

let dialog: HTMLDialogElement;

onMount(() => dialog.showModal());

export function close() {
  dialog.close();
}

// A lock or a sign-out puts its form in the app's place, so the page closes
// with the app instead of standing over the form.
$effect(() => {
  if (views.session?.kind !== "ready") dialog.close();
});
</script>

<dialog
  bind:this={dialog}
  class="page-dialog"
  aria-label={`Page ${pageName(baseName(path))}`}
  {onclose}
>
  <PageView {home} {path} onclose={() => dialog.close()} />
</dialog>

<style>
  .page-dialog {
    width: calc(100vw - 2rem);
    max-width: none;
    height: calc(100dvh - 2rem);
    max-height: none;
    overflow: hidden;
  }

  .page-dialog[open] {
    display: flex;
    flex-direction: column;
  }

  @media (max-width: 639px) {
    .page-dialog {
      width: 100vw;
      height: 100dvh;
      border: 0;
      border-radius: 0;
    }
  }
</style>
