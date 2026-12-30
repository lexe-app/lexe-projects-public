<script lang="ts">
import { onDestroy } from "svelte";
import { MediaQuery } from "svelte/reactivity";
import { baseName } from "../files/files";
import PageView from "../files/PageView.svelte";
import { pageName } from "../files/page";
import { forgetPane, type PaneContent, router } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";

/**
 * The pane: the frame around what the router's viewer shows. It stands in a
 * column beside the chat it was opened from where the window has the room,
 * else in a dialog over the page, and mounts the view of its content's kind.
 */

// Leave 17rem for the sidebar, 24rem for the chat and 27rem for the pane
// even with a large default font.
const wide = new MediaQuery("(min-width: 1100px) and (min-width: 68em)");
const viewer = $derived(router.viewer);
const beside = $derived(!!viewer?.chat && wide.current);
let full = $state(false);
const pane = $derived(beside && !full);
let dialog = $state<HTMLDialogElement>();

/** What names the pane, by what it shows. */
function label(content: PaneContent): string {
  return `Page ${pageName(baseName(content.path))}`;
}

// A lock or sign-out removes Main. A direct switch can leave it mounted.
onDestroy(forgetPane);
$effect.pre(() => {
  const last = router.lastViewer;
  if (!last) return;
  const session = views.session;
  const chat = views.chat;
  if (
    session?.kind !== "ready" ||
    session.account.number !== last.account ||
    (last.chat && (chat?.id !== last.chat || chat.home !== last.content.home))
  ) {
    forgetPane();
  }
});

// Only the chat owns its read. Files keeps its own source open underneath.
$effect.pre(() => {
  const opened = viewer;
  full = false;
  if (!opened) return;
  const opener = document.activeElement;
  const { home, path } = opened.content;
  if (opened.chat) dispatch({ kind: "open_page", home, path });
  return () => {
    if (opened.chat) dispatch({ kind: "close_file", home });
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

/** Steps out one level: full size to the pane, the pane to the composer. */
function leave() {
  if (pane) {
    const box = document.querySelector<HTMLElement>(".composer [role=textbox]");
    if (box) box.focus();
    else history.back();
  } else if (beside) {
    full = false;
  } else {
    history.back();
  }
}
</script>

{#if viewer}
  {@const content = viewer.content}
  {#key viewer.step}
    <dialog
      bind:this={dialog}
      class="page-dialog"
      class:pane
      aria-label={label(content)}
      oncancel={(e) => {
        e.preventDefault();
        leave();
      }}
      onkeydown={(e) => {
        if (pane && e.key === "Escape") leave();
      }}
    >
      {#if content.kind === "page"}
        <PageView
          chat={viewer.chat}
          home={content.home}
          path={content.path}
          onclose={() => history.back()}
          onescape={leave}
          ontoggle={beside ? () => (full = !full) : undefined}
          {full}
        />
      {/if}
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
