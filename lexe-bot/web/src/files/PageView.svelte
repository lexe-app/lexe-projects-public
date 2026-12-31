<script lang="ts">
import { untrack } from "svelte";
import { filesPath, followLink } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { download } from "./download";
import { baseName, copyNotice, formatSize, parentPath, unreachable } from "./files";
import { type FrameMessage, handOver, pageName } from "./page";

/**
 * The page that the file at `path` on home `home` holds, in the frame page's
 * sandbox, under a bar of the client's own: the file's name, its source, a
 * download, a link the page asks to open, and whether the frame removed the
 * page's own scripts. Opened from a chat, it follows its home until it goes, as the chat's own read.
 */
let {
  chat = null,
  home,
  path,
  onclose,
  onescape = onclose,
}: {
  chat?: string | null;
  home: string;
  path: string;
  /** Closes it, from its own button; none where something else does. */
  onclose?: () => void;
  onescape?: () => void;
} = $props();

/**
 * How long an address shows before Open opens it (ms), so that a page can't
 * swap it in as the person clicks.
 */
const SETTLE = 1000;

// A chat's page is the chat's to read, and to close as it goes. Files keeps
// its own read open underneath.
$effect(() => {
  if (!chat) return;
  dispatch({ kind: "open_page", home, path });
  return () => dispatch({ kind: "close_file", home });
});

const homeView = $derived(views.homes.find((h) => h.id === home));
// Files can still be showing the same path when a chat opens it.
const file = $derived.by(() => {
  const shown = homeView?.files.file;
  return shown?.asked_path === path && (shown.page_chat ?? null) === chat
    ? shown
    : null;
});
const contents = $derived(file?.state ?? { kind: "loading" as const });
const name = $derived(file?.name ?? baseName(path));
const shownName = $derived(pageName(name));
const text = $derived(contents.kind === "text" ? contents.text : null);
const notice = $derived.by(() => {
  if (!homeView) return null;
  if (file?.copy) return copyNotice(homeView, views.credits, file.copy.matched_at);
  return chat ? unreachable(homeView, views.credits) : null;
});
const problem = $derived.by(() => {
  if (!chat || !file || text === null) return null;
  if (file.newer === "gone") return "This file no longer exists.";
  if (file.refresh_error) return file.refresh_error;
  return file.newer === "changed" ? "This file has changed." : null;
});

let source = $state(false);
/** The last link the page asked to open, and whether Open opens it yet. */
let link = $state<string | null>(null);
let settled = $state(false);
/** How many of the page's own scripts the frame removed. */
let scripts = $state(0);

// Escape reaches the pane only while focus is inside it. Move focus
// before removing a control that has it: to Close, else to the view.
let view = $state<HTMLDivElement>();
let close = $state<HTMLButtonElement>();
let approval = $state<HTMLDivElement>();
let warning = $state<HTMLDivElement>();
let failure = $state<HTMLDivElement>();

function beforeRemoval(row?: HTMLElement) {
  if (row?.contains(document.activeElement)) {
    (close ?? view)?.focus({ preventScroll: true });
  }
}

$effect.pre(() => {
  if (!problem) beforeRemoval(warning);
  if (contents.kind !== "failed") beforeRemoval(failure);
});

let updated = $state(false);
let readable = false;
let frame: HTMLIFrameElement | undefined;
let replacementFocus: boolean | undefined;
$effect.pre(() => {
  const replacement = !!chat && readable && text !== null;
  // Capture focus before the keyed iframe disappears.
  if (replacement && frame) replacementFocus = document.activeElement === frame;
  readable = text !== null;
  untrack(() => beforeRemoval(approval));
  link = null;
  settled = false;
  scripts = 0;
  updated = replacement;
  if (!replacement) return;
  const timer = setTimeout(() => (updated = false), 2500);
  return () => clearTimeout(timer);
});

$effect(() => {
  if (!link) return;
  settled = false;
  const timer = setTimeout(() => (settled = true), SETTLE);
  return () => clearTimeout(timer);
});

function read() {
  dispatch({ kind: chat ? "open_page" : "read_file", home, path });
}

function mountFrame(node: HTMLIFrameElement, html: string) {
  // A replacement must leave focus on any other control, even one
  // inside the viewer. Opening the viewer still focuses the frame.
  frame = node;
  if (replacementFocus) node.focus({ preventScroll: true });
  const stop = handOver(node, html, told, replacementFocus === undefined);
  replacementFocus = undefined;
  return () => {
    frame = undefined;
    stop();
  };
}

function told(message: FrameMessage) {
  if (message.kind === "escape") onescape?.();
  else if (message.kind === "scripts") scripts = message.count;
  else link = message.url;
}
</script>

<div class="page-view" bind:this={view} tabindex="-1">
  <header class="bar">
    <div class="about">
      <p class="name">Page <bdi>{shownName}</bdi></p>
      <p class="note">Made by your agent. Its own scripts are off here.</p>
    </div>
    {#if updated}<span class="note" role="status">Updated</span>{/if}
    <div class="buttons">
      {#if text !== null}
        <button
          type="button"
          class="secondary sm"
          onclick={() => (source = !source)}
        >
          {source ? "Page" : "Source"}
        </button>
        <button
          type="button"
          class="secondary sm"
          onclick={() => download(name, text)}
        >
          <Icon name="download" size={14} /> Download
        </button>
      {/if}
      {#if onclose}
        <button
          type="button"
          class="ghost icon sm"
          bind:this={close}
          aria-label="Close"
          onclick={onclose}
        >
          <Icon name="x" size={16} />
        </button>
      {/if}
    </div>
  </header>
  {#if link}
    <div class="line link" bind:this={approval}>
      {#key link}
        <!-- Keyboard users can scroll the full address before opening it. -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <!-- biome-ignore lint/a11y/noNoninteractiveTabindex: as above. -->
        <p class="address" tabindex="0">This page links to: {link}</p>
      {/key}
      <a
        class="button secondary sm"
        href={settled ? link : undefined}
        aria-disabled={!settled}
        target="_blank"
        rel="noopener noreferrer nofollow"
      >
        Open
      </a>
    </div>
  {/if}
  {#if scripts > 0}
    <p class="line note">
      This page's own scripts are off here. Download it to open it with them.
    </p>
  {/if}
  {#if notice}
    <p class="line note" role="status">{notice}</p>
  {/if}

  {#if problem}
    <div class="line link" role="status" bind:this={warning}>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- biome-ignore lint/a11y/noNoninteractiveTabindex: a long error scrolls like an address. -->
      <p class="message" tabindex="0">{problem} Showing the last readable version.</p>
      <button type="button" class="secondary sm" onclick={read}>Try again</button>
    </div>
  {/if}

  <div class="stage">
    {#if text !== null && source}
      <!-- Focusable, so that the keyboard can scroll long lines. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- biome-ignore lint/a11y/noNoninteractiveTabindex: as above. -->
      <pre class="text" tabindex="0"><code>{text}</code></pre>
    {:else if text !== null}
      <!-- A new version gets a new frame, so nothing of the last is
      reused. -->
      {#key text}
        <iframe
          title={`Page ${shownName}`}
          sandbox="allow-scripts"
          referrerpolicy="no-referrer"
          src="/frame.html"
          {@attach (node) => mountFrame(node, text)}
        ></iframe>
      {/key}
    {:else if contents.kind === "loading"}
      <p class="none" aria-busy="true"><Spinner size={16} /> Loading</p>
    {:else if contents.kind === "failed"}
      <div class="callout bad" role="alert" bind:this={failure}>
        <Icon name="alert" size={16} />
        <p>{contents.why}</p>
        <button type="button" class="secondary sm" onclick={read}>
          Try again
        </button>
      </div>
    {:else}
      {@const at = file?.path ?? path}
      {@const files = filesPath(home, parentPath(at), at)}
      <p class="none">
        {#if contents.kind === "binary"}
          This file isn't text, so it can't show as a page.
        {:else}
          This file is {formatSize(contents.size)}, too large to show as a
          page.
        {/if}
        <a href={files} onclick={(e) => followLink(e, files)}>
          Open in Files
        </a>
      </p>
    {/if}
  </div>
</div>

<style>
  .page-view {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    outline: none;
  }

  .bar {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--border);
  }

  /* On a narrow screen the buttons go below, so the note shows whole. */
  .about {
    flex: 1 1 16rem;
    min-width: 0;
  }

  .about p {
    margin: 0;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name bdi {
    font-weight: var(--fw-strong);
  }

  .note {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    margin-left: auto;
  }

  .line {
    margin: 0;
    padding: var(--space-2) var(--space-4);
    border-bottom: 1px solid var(--border);
  }

  .link {
    display: flex;
    gap: var(--space-3);
    align-items: center;
  }

  .address,
  .message {
    flex: 1;
    min-width: 0;
    max-height: min(6lh, 20dvh);
    margin: 0;
    overflow-y: auto;
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .link [aria-disabled="true"] {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .stage {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: auto;
  }

  /* A page is drawn for white paper, whatever the client's theme. */
  iframe {
    flex: 1;
    width: 100%;
    border: 0;
    background: white;
  }

  .text {
    margin: 0;
    padding: var(--space-4);
    background: var(--surface-2);
    font-size: 0.8125rem;
    line-height: 1.55;
  }

  .text code {
    font-size: inherit;
  }

  .none {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    margin: 0;
    padding: var(--space-6);
    color: var(--text-muted);
  }

  .callout {
    align-items: center;
    margin: var(--space-6);
  }

  .callout p {
    flex: 1;
  }
</style>
