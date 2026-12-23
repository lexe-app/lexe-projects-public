<script lang="ts">
import { untrack } from "svelte";
import type {
  ErrorView,
  FileView,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import Markdown from "../chat/Markdown.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { decodeBase64, download } from "./download";
import { formatSize, isCsv, shownAs } from "./files";
import { openPage } from "./openPage";
import {
  Changed,
  MAX_DOWNLOAD,
  readFile,
  startDownload,
  TooLarge,
  tooLarge,
} from "./transfers.svelte";

/**
 * A file on a home's computer: its name and size, Download, and what it
 * holds: a picture in place, a PDF to open in the browser's own viewer,
 * markdown as a reply shows it, other text as it is, a page's with View
 * page, or why it can't show here. A file too large for `read_file` is read
 * by ranges, from a home that takes them: a picture or a PDF up to
 * `MAX_SHOWN`, to show, and any file up to `MAX_DOWNLOAD`, to download.
 */
let {
  home,
  name,
  file,
  onretry,
}: {
  home: HomeView;
  /** Its name, as the address gives it until the core has it. */
  name: string;
  file: FileView | null;
  /** Reads it again. */
  onretry: () => void;
} = $props();

/** The largest picture or PDF read by ranges to show. */
const MAX_SHOWN = 32 * 1024 * 1024;

const id = $props.id();
const named = $derived(file?.name ?? name);
const contents = $derived(file?.state ?? { kind: "loading" as const });
const size = $derived(
  contents.kind === "text" ||
    contents.kind === "binary" ||
    contents.kind === "too_large"
    ? contents.size
    : null,
);
const shown = $derived(shownAs(named));
/**
 * Too large for `read_file`, from a home that reads it by ranges, or from
 * this device's copy of it, which the core reads in the home's place.
 */
const large = $derived(
  contents.kind === "too_large" && (home.files.changes_files || !!file?.copy),
);
const saveable = $derived(
  contents.kind === "text" ||
    contents.kind === "binary" ||
    (large && size !== null && size <= MAX_DOWNLOAD),
);

/** The picture or PDF, read whole, as a blob's URL; or why it isn't. */
let blob = $state<
  | { kind: "reading"; done: number; size: number }
  | { kind: "read"; url: string; data: Blob }
  | { kind: "failed"; why: string }
>();

// Each update of the home's view brings the same file anew, so the picture
// or PDF shows anew only as the file, or how it read, changes.
const path = $derived(file?.path);
const read = $derived(contents.kind);
$effect(() => {
  void [path, read, size];
  return untrack(showWhole);
});

/**
 * Shows the picture or PDF: from the bytes `read_file` gave, or else from
 * those read by ranges. Gives what stops the reading and frees the URL.
 */
function showWhole(): (() => void) | undefined {
  if (!file || !shown || shown.kind === "page") return;
  const { type } = shown;
  const show = (data: Blob) => {
    blob = { kind: "read", url: URL.createObjectURL(data), data };
  };
  let stopped = false;

  if (contents.kind === "text") show(new Blob([contents.text], { type }));
  else if (contents.kind === "binary") {
    show(new Blob([decodeBase64(contents.data)], { type }));
  } else if (large && size !== null && size <= MAX_SHOWN) {
    blob = { kind: "reading", done: 0, size };
    readFile(home.id, file.path, {
      limit: MAX_SHOWN,
      type,
      progress: (done, size) => {
        if (!stopped) blob = { kind: "reading", done, size };
      },
      stopped: () => stopped,
    }).then(
      (data) => {
        if (data && !stopped) show(data);
      },
      (e) => {
        if (stopped) return;
        // Past the limit, it grew since it was read whole.
        const why =
          e instanceof Changed || e instanceof TooLarge
            ? `${named} changed while it was opening. Try again.`
            : (e as ErrorView).message;
        blob = { kind: "failed", why };
      },
    );
  }

  return () => {
    stopped = true;
    if (blob?.kind === "read") URL.revokeObjectURL(blob.url);
    blob = undefined;
  };
}

/** Saves it on this device: from memory once read, else by ranges. */
function save() {
  if (blob?.kind === "read") download(named, blob.data);
  else if (contents.kind === "text") download(named, contents.text);
  else if (contents.kind === "binary") {
    download(named, decodeBase64(contents.data));
  } else if (large && file && size !== null) {
    startDownload(home.id, file.path, size);
  }
}
</script>

<article class="open-file" aria-labelledby="{id}-name">
  <header class="file-head">
    <h2 id="{id}-name" class="file-name">{named}</h2>
    {#if size !== null}
      <span class="size">{formatSize(size)}</span>
    {/if}
    {#if saveable}
      <div class="actions">
        {#if shown?.kind === "pdf" && blob?.kind === "read"}
          <a
            class="button secondary sm"
            href={blob.url}
            target="_blank"
            rel="noopener"
          >
            Open PDF
          </a>
        {/if}
        {#if shown?.kind === "page" && file && contents.kind === "text"}
          {@const path = file.asked_path}
          <button
            type="button"
            class="secondary sm"
            onclick={() => openPage(home.id, path)}
          >
            <Icon name="eye" size={14} /> View page
          </button>
        {/if}
        <button type="button" class="secondary sm" onclick={save}>
          <Icon name="download" size={14} /> Download
        </button>
      </div>
    {/if}
  </header>

  {#if contents.kind === "loading"}
    <p class="loading" aria-busy="true"><Spinner size={16} /> Loading</p>
  {:else if contents.kind === "failed"}
    <div class="callout bad" role="alert">
      <Icon name="alert" size={16} />
      <p>{contents.why}</p>
      <button type="button" class="secondary sm" onclick={onretry}>
        Try again
      </button>
    </div>
  {:else if blob?.kind === "reading"}
    <p class="loading" aria-busy="true">
      <Spinner size={16} /> Loading {formatSize(blob.done)} of
      {formatSize(blob.size)}
    </p>
  {:else if blob?.kind === "failed"}
    <div class="callout bad" role="alert">
      <Icon name="alert" size={16} />
      <p>{blob.why}</p>
      <button type="button" class="secondary sm" onclick={onretry}>
        Try again
      </button>
    </div>
  {:else if shown?.kind === "picture" && blob?.kind === "read"}
    <img class="picture" src={blob.url} alt={named} />
  {:else if shown?.kind === "pdf" && blob?.kind === "read"}
    <p class="none">
      Open PDF shows the file in a new tab, in your browser's own viewer.
    </p>
  {:else if contents.kind === "text" && contents.markdown}
    <div class={["body", isCsv(named) && "sheet"]}>
      <Markdown blocks={contents.markdown} />
    </div>
  {:else if contents.kind === "text"}
    <!-- Focusable, so that the keyboard can scroll long lines. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- biome-ignore lint/a11y/noNoninteractiveTabindex: as above. -->
    <pre class="text" tabindex="0"><code>{contents.text}</code></pre>
  {:else if contents.kind === "binary"}
    <p class="none">
      This file isn't text, so it can't be shown here. Download the file,
      then open the downloaded copy.
    </p>
  {:else if contents.kind === "too_large" && !large}
    <p class="none">
      This file is {formatSize(contents.size)}, too large to show or download
      here. Ask lexe.bot about the file in a chat.
    </p>
  {:else if contents.kind === "too_large" && contents.size > MAX_DOWNLOAD}
    <p class="none">{tooLarge(named)}</p>
  {:else if contents.kind === "too_large"}
    <p class="none">
      This file is {formatSize(contents.size)}, too large to show here.
      Download the file, then open the downloaded copy.
    </p>
  {/if}
</article>

<style>
  .open-file {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    min-width: 0;
  }

  .file-head {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-3);
    align-items: center;
  }

  .file-name {
    min-width: 0;
    font-size: var(--fs-lg);
    font-weight: var(--fw-strong);
    overflow-wrap: anywhere;
  }

  .size {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
  }

  .actions {
    display: flex;
    gap: var(--space-2);
    margin-left: auto;
  }

  .picture {
    display: block;
    max-width: 100%;
    max-height: 70vh;
    margin: 0 auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-2);
    object-fit: contain;
  }

  .body {
    --md-bg: var(--surface);
    padding: var(--space-5);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  /* A CSV's table: a column is as wide as its widest cell, up to 20rem of
     text, or in a narrow box to what shows between the 2rem fades of its two
     edges, past which the cell wraps. A table wider than its box scrolls
     sideways: see `.sideways`. */
  .sheet :global(.md table) {
    width: max-content;
    min-width: 100%;
  }

  .sheet :global(:is(th, td)) {
    max-width: min(20rem + 2 * var(--space-3), 100cqi - 2 * 2rem);
  }

  @media (max-width: 639px) {
    .body {
      padding: var(--space-3);
    }
  }

  .text {
    margin: 0;
    padding: var(--space-4);
    overflow-x: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-2);
    font-size: 0.8125rem;
    line-height: 1.55;
  }

  .text code {
    font-size: inherit;
  }

  .loading {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .none {
    color: var(--text-muted);
  }

  .callout {
    align-items: center;
  }

  .callout p {
    flex: 1;
  }
</style>
