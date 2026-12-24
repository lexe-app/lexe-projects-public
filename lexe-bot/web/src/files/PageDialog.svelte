<script lang="ts">
import { onDestroy } from "svelte";
import { MediaQuery } from "svelte/reactivity";
import { forgetPage, router } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";
import { baseName } from "./files";
import PageView from "./PageView.svelte";
import { pageName } from "./page";

// Leave 17rem for the sidebar, 24rem for the chat and 27rem for the page
// even with a large default font.
const wide = new MediaQuery("(min-width: 1100px) and (min-width: 68em)");
const page = $derived(router.viewer);
const beside = $derived(!!page?.chat && wide.current);
let full = $state(false);
const pane = $derived(beside && !full);
let dialog = $state<HTMLDialogElement>();

// A lock or sign-out removes Main. A direct switch can leave it mounted.
onDestroy(forgetPage);
$effect.pre(() => {
  const last = router.lastViewer;
  if (!last) return;
  const session = views.session;
  const chat = views.chat;
  if (
    session?.kind !== "ready" ||
    session.account.number !== last.account ||
    (last.chat && (chat?.id !== last.chat || chat.home !== last.home))
  ) {
    forgetPage();
  }
});

// Only the chat owns its read. Files keeps its own source open underneath.
$effect.pre(() => {
  const opened = page;
  full = false;
  if (!opened) return;
  const opener = document.activeElement;
  if (opened.chat) {
    dispatch({ kind: "open_page", home: opened.home, path: opened.path });
  }
  return () => {
    if (opened.chat) dispatch({ kind: "close_file", home: opened.home });
    if (opener instanceof HTMLElement && dialog?.contains(document.activeElement)) {
      dialog.close();
      opener.focus({ preventScroll: true });
    }
  };
});

// Keep the same frame and slide as the dialog enters or leaves the top layer.
$effect(() => {
  const element = dialog;
  if (!element) return;
  if (pane) element.show();
  else element.showModal();
  element.querySelector<HTMLElement>("iframe, pre")?.focus();
  return () => element.close();
});

function leavePage() {
  if (pane) {
    const box = document.querySelector<HTMLElement>(".composer textarea");
    if (box) box.focus();
    else history.back();
  } else if (beside) {
    full = false;
  } else {
    history.back();
  }
}
</script>

{#if page}
  {#key page.step}
    <dialog
      bind:this={dialog}
      class="page-dialog"
      class:pane
      aria-label={`Page ${pageName(baseName(page.path))}`}
      oncancel={(e) => {
        e.preventDefault();
        leavePage();
      }}
      onkeydown={(e) => {
        if (pane && e.key === "Escape") leavePage();
      }}
    >
      <PageView
        chat={page.chat}
        home={page.home}
        path={page.path}
        onclose={() => history.back()}
        onescape={leavePage}
        ontoggle={beside ? () => (full = !full) : undefined}
        {full}
      />
    </dialog>
  {/key}
{/if}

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

  .page-dialog.pane {
    position: static;
    width: auto;
    height: 100%;
    min-width: 0;
    min-height: 0;
    margin: 0;
    border: 0;
    border-left: 1px solid var(--border);
    border-radius: 0;
    box-shadow: none;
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
