<script lang="ts">
import { onDestroy, tick } from "svelte";
import { edits } from "../files/edit.svelte";
import FilesTab from "../files/FilesTab.svelte";
import { baseName } from "../files/files";
import PageView from "../files/PageView.svelte";
import { pageName } from "../files/page";
import {
  folderPlace,
  forgetPane,
  router,
} from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import type { IconName } from "../ui/icons";
import PanelHandle from "./PanelHandle.svelte";
import TabsButton from "./TabsButton.svelte";
import {
  chatShown,
  hidePanel,
  openTab,
  panelShown,
  type Tab,
  tabMayGo,
  tabsOf,
  wide,
} from "./tabs.svelte";

/**
 * The panel that shows a chat's tabs: beside the chat where the window has
 * the room, at the width its handle sets, else over it, full screen. A page
 * opened from Files shows in a dialog over Files instead.
 */

const id = $props.id();
const viewer = $derived(router.viewer);
/** A page opened from Files, over it. */
const overFiles = $derived(
  viewer?.content.kind === "page" && !viewer.chat ? viewer.content : null,
);
const chat = $derived(chatShown());
const tabs = $derived(chat ? tabsOf(chat) : undefined);
const shown = $derived(!!tabs && panelShown(tabs));
const beside = $derived(shown && wide.current);
const current = $derived(tabs?.current);
let panel = $state<HTMLDialogElement>();
let strip = $state<HTMLElement>();
/** Whether the strip cuts off a tab at its start, and at its end. */
let clipped = $state({ start: false, end: false });
let dialog = $state<HTMLDialogElement>();

// A lock or sign-out removes Main. A direct switch can leave it mounted.
onDestroy(forgetPane);
$effect.pre(() => {
  const last = router.lastViewer;
  if (!last) return;
  const session = views.session;
  if (
    session?.kind !== "ready" ||
    session.account.number !== last.account ||
    (last.chat && views.chat?.id !== last.chat)
  ) {
    forgetPane();
  }
});

// The panel stands beside the chat, or covers it as a modal dialog.
$effect(() => {
  const element = panel;
  if (!element || !shown) return;
  if (beside) element.show();
  else element.showModal();
  return () => element.close();
});

// A tab that comes forward takes the focus, as a tab opened from a link
// does, and scrolls whole into the strip; the tabs of a chat shown again
// leave it where it is.
let focused: { chat: string | null; active: number | null } | undefined;
$effect(() => {
  const now = { chat, active: tabs?.active ?? null };
  const was = focused;
  focused = now;
  if (was?.chat !== now.chat || now.active === null) return;
  if (now.active === was.active) return;
  tick().then(() => {
    const tab = strip?.querySelector<HTMLElement>("[aria-selected='true']");
    tab?.focus({ preventScroll: true });
    tab?.parentElement?.scrollIntoView({ block: "nearest", inline: "nearest" });
    measure();
  });
});

// A page from Files: the opener gets the focus back once it closes.
$effect.pre(() => {
  if (!overFiles) return;
  const opener = document.activeElement;
  return () => {
    if (opener instanceof HTMLElement && dialog?.contains(document.activeElement)) {
      dialog.close();
      opener.focus({ preventScroll: true });
    }
  };
});
$effect(() => {
  const element = dialog;
  if (!element) return;
  element.showModal();
  element.querySelector<HTMLElement>("iframe, pre")?.focus();
  return () => element.close();
});

/** Measures which ends of the strip cut off a tab. */
function measure() {
  if (!strip) return;
  const { scrollLeft, scrollWidth, clientWidth } = strip;
  clipped = {
    start: scrollLeft > 1,
    end: scrollLeft + clientWidth < scrollWidth - 1,
  };
}

// Again as the strip's width changes. A tab that comes forward measures it
// too, once scrolled into it.
$effect(() => {
  const element = strip;
  if (!element) return;
  const observer = new ResizeObserver(measure);
  observer.observe(element);
  return () => observer.disconnect();
});

/** The words a tab goes by. */
function label(tab: Tab): string {
  const { content } = tab;
  if (content.kind === "page") return pageName(baseName(content.path));
  const { home, path, file, trash } = content.place;
  if (trash) return "Trash";
  if (file !== null) return baseName(file);
  if (path === "" || path === "~") {
    return views.homes.find((h) => h.id === home)?.name ?? "Files";
  }
  return baseName(path.replace(/\/+$/, ""));
}

/** The icon a tab shows. */
function icon(tab: Tab): IconName {
  const { content } = tab;
  if (content.kind === "page") return "page";
  if (content.place.trash) return "trash";
  return content.place.file === null ? "folder" : "file";
}

/** Shows tab `to`, once an edit in the tab shown may go. */
async function select(to: number) {
  if (!tabs || to === tabs.active || !(await tabMayGo())) return;
  tabs.active = to;
}

/**
 * Closes tab `id`, once an edit in it may go. The last one hides the panel,
 * and gives the message box the focus.
 */
async function close(id: number) {
  if (!tabs || (id === tabs.active && !(await tabMayGo()))) return;
  if (tabs.tabs.length === 1) await toComposer();
  tabs.close(id);
}

/** Opens another file browser at the chat's home. */
function add() {
  const home = views.chat?.home;
  if (!chat || !home) return;
  openTab(chat, { kind: "files", place: folderPlace(home) }, true);
}

/** Moves between the tabs by the arrow keys, Home and End. */
function onstripkey(e: KeyboardEvent) {
  if (!tabs?.tabs.length) return;
  const at = tabs.tabs.findIndex((tab) => tab.id === tabs.active);
  const last = tabs.tabs.length - 1;
  const to = {
    ArrowLeft: at > 0 ? at - 1 : last,
    ArrowRight: at < last ? at + 1 : 0,
    Home: 0,
    End: last,
  }[e.key];
  if (to === undefined) return;
  e.preventDefault();
  select(tabs.tabs[to].id);
}

/**
 * Gives the message box the focus, the tabs left open; over the chat, the
 * panel goes first.
 */
async function toComposer() {
  if (tabs && !beside && shown) {
    // Closed at once, as the step back that hides it comes later: until then
    // it would keep the message box out of reach.
    panel?.close();
    hidePanel(tabs);
  }
  await tick();
  document.querySelector<HTMLElement>(".composer [role=textbox]")?.focus();
}

/** Takes Escape that nothing in the panel took, as an edit's is its own. */
function onkeydown(e: KeyboardEvent) {
  if (e.key !== "Escape" || e.defaultPrevented || edits.home) return;
  e.preventDefault();
  toComposer();
}
</script>

{#if overFiles}
  {#key viewer?.step}
    <dialog
      bind:this={dialog}
      class="page-dialog"
      aria-label={`Page ${pageName(baseName(overFiles.path))}`}
      oncancel={(e) => {
        e.preventDefault();
        history.back();
      }}
    >
      <PageView
        home={overFiles.home}
        path={overFiles.path}
        onclose={() => history.back()}
      />
    </dialog>
  {/key}
{:else if chat && tabs?.tabs.length}
  <dialog
    bind:this={panel}
    class="page-dialog tabs-panel"
    class:pane={beside}
    aria-label="Panel"
    oncancel={(e) => {
      e.preventDefault();
      if (!edits.home) toComposer();
    }}
    {onkeydown}
  >
    {#if beside}
      <PanelHandle {tabs} />
    {/if}
    <div class="strip-row">
      {#if !beside}
        <button type="button" class="ghost sm back" onclick={toComposer}>
          <Icon name="chevron-left" size={16} />
          <span class="back-label">Chat</span>
        </button>
        <span class="divider" aria-hidden="true"></span>
      {/if}
      <div
        class="strip"
        role="tablist"
        aria-label="Tabs"
        tabindex="-1"
        class:fade-start={clipped.start}
        class:fade-end={clipped.end}
        bind:this={strip}
        onkeydown={onstripkey}
        onscroll={measure}
      >
        {#each tabs.tabs as tab (tab.id)}
          {@const selected = tab.id === tabs.active}
          {@const name = label(tab)}
          <!-- A middle click closes the tab, as in a web browser; its X is
          the way for the keyboard. -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <!-- biome-ignore lint/a11y/noStaticElementInteractions: as above. -->
          <div
            class={["tab", selected && "selected"]}
            onmousedown={(e) => {
              if (e.button === 1) e.preventDefault();
            }}
            onauxclick={(e) => {
              if (e.button !== 1) return;
              e.preventDefault();
              close(tab.id);
            }}
          >
            <button
              type="button"
              role="tab"
              id="{id}-tab-{tab.id}"
              class="tab-name"
              aria-selected={selected}
              aria-controls="{id}-view"
              tabindex={selected ? 0 : -1}
              title={name}
              onclick={() => select(tab.id)}
            >
              <Icon name={icon(tab)} size={14} />
              <span class="name">{name}</span>
            </button>
            <button
              type="button"
              class="close"
              aria-label="Close {name}"
              title="Close"
              tabindex={selected ? 0 : -1}
              onclick={() => close(tab.id)}
            >
              <Icon name="x" size={14} />
            </button>
          </div>
        {/each}
      </div>
      <button
        type="button"
        class="ghost icon sm add"
        aria-label="New file browser tab"
        title="New tab"
        onclick={add}
      >
        <Icon name="plus" size={16} />
      </button>
      <TabsButton {chat} home={views.chat?.home} place="panel" />
    </div>
    <div
      class="view"
      id="{id}-view"
      role="tabpanel"
      aria-labelledby={current ? `${id}-tab-${current.id}` : undefined}
    >
      {#if current}
        {@const tab = current}
        {@const content = tab.content}
        {#key tab.id}
          {#if content.kind === "page"}
            <PageView
              {chat}
              home={content.home}
              path={content.path}
              onescape={toComposer}
            />
          {:else}
            <FilesTab
              {chat}
              place={content.place}
              onmove={(place) => tabs?.move(tab.id, place)}
            />
          {/if}
        {/key}
      {/if}
    </div>
  </dialog>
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

  /* Its handle reaches over the chat's edge. */
  .page-dialog.pane {
    position: relative;
    overflow: visible;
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

  /* The page's own colour, as the main area has. */
  .tabs-panel {
    background: var(--bg);
  }

  /* Over the chat, the whole screen, as a phone's page. */
  .tabs-panel:not(.pane) {
    width: 100vw;
    height: 100dvh;
    margin: 0;
    padding-top: env(safe-area-inset-top);
    border: 0;
    border-radius: 0;
  }

  @media (max-width: 639px) {
    .page-dialog {
      width: 100vw;
      height: 100dvh;
      border: 0;
      border-radius: 0;
    }
  }

  /* The way back to the chat, the tabs, the button for another, then the
     tabs button. As tall as the chat's header and as far from the window's
     edge as its last control, so that the tabs button stands where the
     header has it. */
  .strip-row {
    display: flex;
    flex: none;
    gap: var(--space-1);
    align-items: center;
    height: calc(3.5rem + 1px);
    padding: 0 var(--space-3) 0 var(--space-2);
    overflow: clip;
    border-bottom: 1px solid var(--border);
    background: var(--bg-sidebar);
  }

  .back,
  .add {
    flex: none;
  }

  .strip-row > :global(.tabs-toggle) {
    margin-left: auto;
  }

  /* On a phone, the way back is its arrow alone, to leave the tabs room. */
  @media (max-width: 479px) {
    .back {
      width: 2rem;
      padding: 0;
    }

    .back-label {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }

  /* Between the way back and the tabs, which scroll under it. */
  .divider {
    flex: none;
    align-self: center;
    width: 1px;
    height: 1.25rem;
    background: var(--border);
  }

  /* As many tabs as fit, the rest a scroll away, on the row's middle. */
  .strip {
    display: flex;
    align-self: stretch;
    align-items: center;
    gap: 2px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
    outline: none;
  }

  /* An end with a tab cut off fades, so that the strip reads as scrolled. */
  .strip.fade-start {
    mask-image: linear-gradient(to right, transparent, #000 2rem);
  }

  .strip.fade-end {
    mask-image: linear-gradient(to left, transparent, #000 2rem);
  }

  .strip.fade-start.fade-end {
    mask-image: linear-gradient(
      to right,
      transparent,
      #000 2rem,
      #000 calc(100% - 2rem),
      transparent
    );
  }

  /* A tab, its name then its X, as tall as the row's buttons. The one shown
     takes the colour of what is under the strip. */
  .tab {
    display: flex;
    container-type: inline-size;
    flex: 0 1 auto;
    align-items: center;
    width: 12rem;
    min-width: 6rem;
    height: 2rem;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
  }

  .tab:hover {
    background: var(--surface-2);
    color: var(--text);
  }

  .tab.selected {
    border-color: var(--border);
    background: var(--bg);
    color: var(--text-strong);
  }

  .tab-name {
    display: flex;
    flex: 1;
    gap: var(--space-2);
    justify-content: flex-start;
    min-width: 0;
    height: 100%;
    padding: 0 var(--space-1) 0 var(--space-3);
    border: 0;
    border-radius: inherit;
    background: none;
    color: inherit;
    font-weight: var(--fw-label);
  }

  .tab-name:hover {
    background: none;
  }

  .tab-name:focus-visible {
    outline-offset: -2px;
  }

  .tab-name > :global(svg) {
    flex: none;
  }

  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .close {
    flex: none;
    width: 1.5rem;
    height: 1.5rem;
    margin-right: var(--space-1);
    padding: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: inherit;
  }

  .close:hover {
    background: var(--surface-3);
    color: var(--text-strong);
  }

  /* A tab squeezed narrow keeps its name and drops its X, unless shown, as
     in a web browser; a middle click still closes it. */
  @container (width < 8rem) {
    .tab:not(.selected) .close {
      display: none;
    }
  }

  /* Its own layers, as a file's sticky bars, stay under the handle. */
  .view {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: clip;
    isolation: isolate;
  }

  /* Faded while a drag let go there would hide the panel. */
  .tabs-panel:has(> :global(.handle.hides)) > :is(.strip-row, .view) {
    opacity: 0.35;
  }

  /* A table's words stay whole in the panel: its columns are as wide as
     their longest words, and a table wider than the panel scrolls sideways,
     as a wide one does. */
  .view :global(.md :is(th, td)) {
    overflow-wrap: normal;
  }

  /* A file browser's head as wide as what it heads, in line with it. */
  .view :global(.files-head) {
    width: 100%;
    max-width: 48rem;
    margin-inline: auto;
    padding-inline: var(--gutter);
  }
</style>
