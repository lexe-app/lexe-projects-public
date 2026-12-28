<script lang="ts">
import { onDestroy, tick, untrack } from "svelte";
import type {
  ErrorView,
  FileSaveState,
  FileState,
  FileView,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import Markdown from "../chat/Markdown.svelte";
import { device } from "../lib/device.svelte";
import { dispatch, taken } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { toast } from "../ui/toast.svelte";
import { askChanged, withdrawChanged } from "./ChangedDialog.svelte";
import { decodeBase64, download } from "./download";
import {
  askOver,
  discardChanges,
  edits,
  focusStrays,
  MAX_EDIT,
  mended,
  notePlace,
  readText,
  refocus,
  settleCaret,
  toBox,
  toFile,
} from "./edit.svelte";
import { formatSize, isCsv, isEditable, shownAs } from "./files";
import { keepPlace } from "./keepPlace";
import { openPage } from "./openPage";
import {
  Changed,
  MAX_DOWNLOAD,
  readFile,
  startDownload,
  TooLarge,
  tooLarge,
  writeBytes,
} from "./transfers.svelte";

/**
 * A file on a home's computer: its name and size, Download, and what it
 * holds: a picture in place, a PDF to open in the browser's own viewer,
 * markdown as a reply shows it, other text as it is, a page's with View
 * page, or why it can't show here. A file too large for `read_file` is read
 * by ranges, from a home that takes them: a picture or a PDF up to
 * `MAX_SHOWN`, to show, and any file up to `MAX_DOWNLOAD`, to download.
 *
 * Text that its home lets change is edited where it shows, or in the place
 * of what its source renders as. While it is, the page holds on to the file
 * as it was at Edit, whatever the views say of it or its home, so that
 * nothing typed is lost.
 */
let {
  home,
  name,
  file,
  headHeight = $bindable(0),
  onretry,
  onsaved,
  scrolled = false,
}: {
  home: HomeView;
  /** Its name, as the address gives it until the core has it. */
  name: string;
  file: FileView | null;
  /** How tall its head is, in px, for the page to keep a caret clear of. */
  headHeight?: number;
  /** Reads it again. */
  onretry: () => void;
  /** Hears that an edit of it was written to its home. */
  onsaved: () => void;
  /** Whether the page has scrolled, its head then over what it holds. */
  scrolled?: boolean;
} = $props();

/** The largest picture or PDF read by ranges to show. */
const MAX_SHOWN = 32 * 1024 * 1024;

const id = $props.id();
/**
 * The file that the edit goes on from: as it was at Edit, or as a save or a
 * write of the edit's text has left it since.
 */
let began = $state.raw<{
  text: string;
  size: number;
  version: string;
  path: string;
  /**
   * Its text at Edit, which the box was filled with. The box's text is read
   * by whether this had a last line end, whatever the edit goes on from since.
   */
  first: string;
}>();
const named = $derived(began ? edits.name : (file?.name ?? name));
/** What it holds: while it is edited, the text that the edit began from. */
const contents = $derived<FileState>(
  began
    ? { kind: "text", text: began.text, size: began.size, markdown: null }
    : (file?.state ?? { kind: "loading" }),
);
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

// --- Editing --- //

const editing = $derived(began !== undefined);
/** The text that the edit goes on from, as a box has it. */
const original = $derived(began && toBox(began.text));

/** A `save_file` went, and how it ended hasn't shown. */
let sent = $state(false);
/** What that dispatch changed has come: `file.save` is now this save's. */
let awaiting = $state(false);
/** The write that replaces the file is under way. */
let writing = $state(false);
/** What that write wrote shows until the file is read again. */
let held = $state(false);
/** That read has begun. */
let rereading = false;
/** The text that the save or write under way took from the box. */
let taking: string | undefined;
const busy = $derived(sent || writing || held);
const waking = $derived(
  sent && file?.save?.kind === "saving" && file.save.waking,
);
$effect(() => {
  edits.saving = sent || writing;
});

let article = $state<HTMLElement>();
let head = $state<HTMLElement>();
let box = $state<HTMLElement>();
let editButton = $state<HTMLButtonElement>();

const text = $derived(contents.kind === "text" ? contents.text : null);
/** Whether it may be edited: text that shows as such, and isn't too long. */
const canEdit = $derived(
  !!file?.editable &&
    typeof file.version === "string" &&
    contents.kind === "text" &&
    contents.size <= MAX_EDIT &&
    isEditable(named),
);

/** The box that the text being edited was put in, if this edit has one. */
let filled: HTMLElement | undefined;

// The page writes the text into its box, and not the template, since edits
// change the box under it. A box that has the text already isn't touched, so
// that nothing in it moves. One being edited gets its text once, as it comes
// in a rendered page's place: what it holds from then on is the user's,
// whatever comes of the file, and whatever the edit goes on from.
$effect(() => {
  const now = original ?? (text === null ? null : toBox(text));
  if (!box || now === null) return;
  if (original !== undefined && filled === box) return;
  if (mended(readText(box), now) !== now) box.textContent = now;
  filled = original === undefined ? undefined : box;
});

// The page makes this anew for another file.
onDestroy(stop);

/** Ends editing, whatever was typed, and a question about its save. */
export function stop() {
  began = taking = undefined;
  sent = awaiting = writing = held = rereading = false;
  edits.home = null;
  edits.unsaved = edits.saving = false;
  withdrawChanged();
}

/** When a save last ended, and Download took Save's place. */
let savedAt = Number.NEGATIVE_INFINITY;
/** How long Download then ignores clicks, in ms: one may be meant for Save. */
const AFTER_SAVE = 1000;

/** How far a rendered page was scrolled when its source took its place. */
let scrolledTo: number | undefined;
const scroller = () => head?.closest<HTMLElement>(".files");

/**
 * Ends editing, back at the place in a rendered page where it began. Edit
 * gets the focus if the file had it or nothing did, and not from where the
 * user has put it.
 */
async function leave() {
  const mine = focusStrays(article);
  stop();
  await tick();
  const to = scrolledTo;
  scrolledTo = undefined;
  if (to !== undefined) scroller()?.scrollTo({ top: to, behavior: "instant" });
  if (mine) editButton?.focus({ preventScroll: true });
}

/**
 * The file holds the text that was taken from the box. Ends the edit, unless
 * the box has other text by now, as an input method's goes in whatever the
 * page does: the edit then goes on, with that text yet to save, and nothing
 * in the box is touched. It goes on from the file as it shows, if what shows
 * is known to be the file as `read` since.
 */
function landed(read = true) {
  if (!box || !began || draft() === taking) {
    savedAt = performance.now();
    leave();
    return;
  }
  const state = file?.state;
  if (read && state?.kind === "text" && typeof file?.version === "string") {
    const { text, size } = state;
    began = { ...began, text, size, version: file.version };
  }
  taking = undefined;
  held = rereading = false;
  edits.unsaved = true;
  refocus(head);
}

/** Makes the text editable where it is, the caret at the first line in sight. */
async function edit() {
  if (!canEdit || !file?.version || contents.kind !== "text") return;
  scrolledTo = contents.markdown ? scroller()?.scrollTop : undefined;
  const { path, version } = file;
  edits.name = named;
  edits.home = home;
  const { text, size } = contents;
  began = { text, size, version, path, first: text };
  await tick();
  if (!box) return;
  placeCaret(box);
  box.focus({ preventScroll: true });
  notePlace(box);
}

/** Puts the caret at the first line that shows, unless text is selected. */
function placeCaret(box: HTMLElement) {
  const selection = getSelection();
  if (!selection) return;
  const chosen = selection.rangeCount ? selection.getRangeAt(0) : null;
  if (chosen && !chosen.collapsed && box.contains(chosen.startContainer)) {
    return;
  }
  // In the text's first line, or in the first that shows whole.
  const { left, top } = box.getBoundingClientRect();
  const under = head?.getBoundingClientRect().bottom ?? 0;
  const y = Math.max(top + 27, under + 22);
  const at = document.caretPositionFromPoint?.(left + 18, y);
  const inside = at && box.contains(at.offsetNode);
  selection.collapse(
    inside ? at.offsetNode : (box.firstChild ?? box),
    inside ? at.offset : 0,
  );
}

/** The text as edited, as the box holds it. Fails where no text is edited. */
function draft(): string {
  if (!box || !began) throw new Error("No text is edited.");
  return mended(readText(box), began.first);
}

/** Puts the text back as it was, once any edits may go. */
async function cancel() {
  if (busy) return;
  if (edits.unsaved && !(await discardChanges())) return;
  if (box && original !== undefined && draft() !== original) {
    box.textContent = original;
  }
  await leave();
}

/**
 * Saves the text over the file that the edit began from. The edit ends once
 * the save lands, and goes on if it fails. Whether the file is still that
 * one is the save's to find, also where the page says that it changed: the
 * core knows a change that is this text, left by a save whose answer was
 * lost, and one that was changed back.
 */
async function saveText() {
  if (!began || !edits.unsaved || busy) return;
  const { path, version: base } = began;
  taking = draft();
  sent = true;
  const refused = (error: ErrorView) => {
    sent = false;
    failed(error.message);
  };
  dispatch(
    { kind: "save_file", home: home.id, path, text: taking, base },
    refused,
  );
  // Until what the dispatch changed has come, `file.save` may still be the
  // last save's. If this one ended at once in the same way, nothing comes, so
  // no update can be waited for: only the time in which one would have come.
  await new Promise((resolve) => setTimeout(resolve));
  taken(refused);
  if (sent) awaiting = true;
}

// Runs once for each save, as it ends.
$effect(() => {
  if (!awaiting) return;
  const save = file?.save;
  if (save?.kind !== "saving") untrack(() => took(save));
});

/** What the save came to: `save`, or none once it landed. */
function took(save: Exclude<FileSaveState, { kind: "saving" }> | null = null) {
  awaiting = sent = false;
  if (save?.kind === "changed") {
    ask(file?.newer === "gone" ? "gone" : "changed");
  } else if (save) failed(save.why);
  // With no other version to show, nothing came of the save, as where the
  // view is no longer the home's: the edit stays.
  else if (file?.version && file.version !== began?.version) {
    onsaved();
    landed();
  } else refocus(head);
}

/** Says why a save failed. The edit goes on, unless the page has gone. */
function failed(why: string) {
  toast({ message: why, tone: "error" });
  if (began) refocus(head);
}

/**
 * Asks what to do about a file that a save found `changed` or `gone`, and
 * does it.
 */
async function ask(kind: "changed" | "gone") {
  const answer = await askOver(() => askChanged(named, kind), "keep");
  // The edit may have ended meanwhile, and the question with it.
  if (!began) return;
  if (answer === "show") {
    stop();
    onretry();
  } else if (answer === "replace") await replace();
}

/** Writes the text over the file, whatever it holds, then reads it again. */
async function replace() {
  if (!began) return;
  const edit = began;
  writing = true;
  const typed = draft();
  const text = toFile(typed, edit.text);
  const data = new Blob([text]);
  try {
    await writeBytes(home.id, edit.path, data, true);
  } catch (e) {
    writing = false;
    failed((e as ErrorView).message);
    return;
  }
  // The page may have gone meanwhile, and another file be open.
  if (began !== edit) return;

  // The box keeps what was written, still saving, until the file is read.
  held = true;
  taking = typed;
  began = { ...edit, text, size: data.size };
  edits.unsaved = draft() !== typed;
  writing = false;
  onsaved();
  onretry();
}

// A write that replaced the file ends once the file is read again: the box
// keeps its look until then, and gives way once, to the file as it reads now.
// The text is written, so it ends as well where no read will tell: the home
// is out of reach before it answers, or the file has gone from view.
$effect(() => {
  if (!held) return;
  const state = file?.state;
  if (!state || home.state.kind !== "online") untrack(() => landed(false));
  else if (state.kind === "loading") rereading = true;
  else if (rereading || (state.kind === "text" && state.text === began?.text)) {
    untrack(landed);
  }
});

/**
 * Keeps the second click of a double click from the button that took the
 * place, under the pointer, of the one the first click pressed. Its press
 * moves no focus either, so that the text keeps it after a double click on
 * Edit.
 */
function firstClickOnly(e: MouseEvent) {
  if (e.detail <= 1) return;
  e.preventDefault();
  e.stopPropagation();
}

function onkeydown(e: KeyboardEvent) {
  if (!editing || e.isComposing || document.querySelector("dialog[open]")) {
    return;
  }
  if (e.key === "Escape") {
    // Escape is the edit's where it is pressed in the file or on nothing,
    // and nothing else took it: a menu, the drawer and a field have theirs.
    const at = e.target instanceof Node ? e.target : null;
    const here = !at || at === document.body || !!article?.contains(at);
    if (e.defaultPrevented || !here) return;
    e.preventDefault();
    cancel();
  } else if (e.key === "s" && (e.metaKey || e.ctrlKey) && !e.altKey) {
    e.preventDefault();
    saveText();
  }
}

/** Wraps the text's long lines, or no longer, with the page where it was. */
async function toggleWrap() {
  const toggle = () => {
    device.setWordWrap(!device.wordWrap);
    return tick();
  };
  const page = scroller();
  if (box && head && page) {
    await keepPlace({ box, head, scroller: page }, editing, toggle);
  } else await toggle();
}

/** What the box takes while it is edited. */
const editingBox = $derived({
  role: "textbox",
  "aria-multiline": true,
  "aria-label": `Text of ${named}`,
  autocapitalize: "off" as const,
  spellcheck: false,
  oninput: (e: Event) => {
    // The browser scrolls to the caret after this, so the caret is settled
    // first. An input method's text keeps its caret as it is.
    if (!(e as InputEvent).isComposing) settleCaret();
    edits.unsaved = draft() !== original;
  },
  // While it saves, the text stays as it was sent, but for an input
  // method's, which no page can refuse.
  "aria-readonly": busy,
  onbeforeinput: (e: Event) => {
    if (busy) e.preventDefault();
  },
});

/** Saves it on this device: from memory once read, else by ranges. */
function save() {
  if (performance.now() - savedAt < AFTER_SAVE) return;
  if (blob?.kind === "read") download(named, blob.data);
  else if (contents.kind === "text") download(named, contents.text);
  else if (contents.kind === "binary") {
    download(named, decodeBase64(contents.data));
  } else if (large && file && size !== null) {
    startDownload(home.id, file.path, size);
  }
}
</script>

<svelte:window {onkeydown} />
<svelte:document onselectionchange={() => editing && box && notePlace(box)} />

<article class="open-file" aria-labelledby="{id}-name" bind:this={article}>
  <header
    class={["file-head", text !== null && "stays", scrolled && "scrolled"]}
    bind:this={head}
    bind:offsetHeight={headHeight}
  >
    <h2 id="{id}-name" class="file-name">{named}</h2>
    {#if size !== null}
      <span class="size">{formatSize(size)}</span>
    {/if}
    {#if saveable}
      <!-- Both sets of buttons keep their room, so that the head stays as
      wide and tall as it is when one gives way to the other. -->
      <!-- The buttons in it take the keyboard themselves. -->
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class="sets"
        onmousedowncapture={firstClickOnly}
        onclickcapture={firstClickOnly}
      >
        <div class={["actions", editing && "away"]}>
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
          {#if shown?.kind === "page" && contents.kind === "text"}
            <button
              type="button"
              class="secondary sm"
              onclick={() => file && openPage(home.id, file.asked_path)}
            >
              <Icon name="eye" size={14} /> View page
            </button>
          {/if}
          {#if canEdit || editing}
            <button
              bind:this={editButton}
              type="button"
              class="secondary sm"
              onclick={edit}
            >
              <Icon name="pencil" size={14} /> Edit
            </button>
          {/if}
          <button type="button" class="secondary sm" onclick={save}>
            <Icon name="download" size={14} /> Download
          </button>
        </div>
        {#if canEdit || editing}
          <div class={["actions", !editing && "away"]}>
            <button
              type="button"
              class="secondary sm"
              disabled={busy}
              onclick={cancel}
            >
              Cancel
            </button>
            <button
              type="button"
              class="sm"
              disabled={busy || !edits.unsaved}
              onclick={saveText}
            >
              <!-- As wide for each word, so that Cancel stays in place. -->
              <span class="words">
                <span class={["word", busy && "away"]}>Save</span>
                <span class={["word", (!busy || waking) && "away"]}>
                  <Spinner size={14} /> Saving
                </span>
                <span class={["word", !waking && "away"]}>
                  <Spinner size={14} /> Waking
                </span>
              </span>
            </button>
          </div>
        {/if}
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
    <!-- Word wrap, over the text's corner. Its press takes no focus from
    the text. -->
    <div class={["corner", editing && "editing"]}>
      <button
        type="button"
        class="ghost icon sm word-wrap"
        aria-label="Word wrap"
        title="Word wrap"
        aria-pressed={device.wordWrap}
        onmousedown={(e) => e.preventDefault()}
        onclick={toggleWrap}
      >
        <Icon name="wrap-text" />
      </button>
    </div>
    <!-- The same element while it is edited, so that nothing in it moves. -->
    <!-- Focusable, so that the keyboard can scroll long lines. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- biome-ignore lint/a11y/noNoninteractiveTabindex: as above. -->
    <pre tabindex="0"
      class={["text", device.wordWrap && "wrap", editing && "editing"]}
      contenteditable={editing ? "plaintext-only" : undefined}
      bind:this={box}
      {...editing ? editingBox : {}}
    ></pre>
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
    /* Word wrap's button: its size, how far it is from the top and right
       edges of the text it is over, how tall its corner so is, and how wide
       the strip that the text leaves it. */
    --wrap-size: 1.75rem;
    --wrap-inset: var(--space-3);
    --wrap-corner: calc(var(--wrap-size) + 2 * var(--wrap-inset));
    --wrap-strip: calc(var(--wrap-size) + var(--wrap-inset) + var(--space-1));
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

  /* Stays under the path, so that the buttons are in reach from anywhere in
     the text. */
  .file-head.stays {
    position: sticky;
    z-index: 9;
    top: var(--bar);
    margin-block: calc(-1 * var(--space-2));
    padding-block: var(--space-2);
    background: var(--bg);
  }

  .file-head.stays.scrolled {
    box-shadow: 0 1px var(--border);
  }

  .sets {
    display: grid;
    margin-left: auto;
  }

  .actions {
    display: flex;
    grid-area: 1 / 1;
    gap: var(--space-2);
    justify-content: flex-end;
  }

  .away {
    visibility: hidden;
  }

  .words {
    display: grid;
  }

  .word {
    display: flex;
    grid-area: 1 / 1;
    gap: var(--space-2);
    align-items: center;
    justify-content: center;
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

  /* Word wrap's button, at the text's top right corner: over the text, and
     under the head once the page scrolls. The corner is as tall as the
     button with the room over and under it, so the button stops that far
     above the text's end. It is under the bars that are under the text. */
  .corner {
    --corner-edge: 1px;
    position: sticky;
    z-index: 1;
    top: calc(var(--bar) + var(--file-head, 3rem));
    display: flex;
    justify-content: flex-end;
    height: var(--wrap-corner);
    pointer-events: none;
  }

  /* The ring of a text being edited is wider than its border. */
  .corner.editing {
    --corner-edge: 2px;
  }

  /* A plate of the text's colour under the button, from a little before it
     to the text's edge, so that no letter of a long line shows through the
     button, touches it or shows past it. The edge is the text's border. */
  .corner::before {
    position: absolute;
    top: var(--wrap-inset);
    right: var(--corner-edge);
    width: calc(var(--wrap-strip) - var(--corner-edge));
    height: var(--wrap-size);
    background: var(--surface-2);
    content: "";
  }

  .corner.editing::before {
    background: var(--surface);
  }

  /* On the text's first line, and as far from the right edge. Its edge
     marks it as a button among the text's lines. Quiet until hovered or on,
     as a code block's Wrap. */
  .corner .word-wrap {
    position: relative;
    width: var(--wrap-size);
    height: var(--wrap-size);
    margin: var(--wrap-inset) var(--wrap-inset) 0 0;
    border-color: var(--border);
    color: var(--text-muted);
    pointer-events: auto;
  }

  .corner .word-wrap:hover,
  .corner .word-wrap[aria-pressed="true"] {
    background: var(--surface-3);
    color: var(--text-strong);
  }

  /* On: a darker edge too, so that it isn't taken for the fill that a
     pointer over a button gives. */
  .corner .word-wrap[aria-pressed="true"] {
    border-color: var(--text-muted);
  }

  /* A touch leaves a button "under the pointer": no fill then, which would
     look pressed after a press that turned it off. */
  @media (hover: none) {
    .corner .word-wrap[aria-pressed="false"]:hover {
      background: transparent;
      color: var(--text-muted);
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

    /* A strip at its right edge for Word wrap's button and its plate: no
       wrapped line ends under them, and the caret at a long line's end stops
       before them. A long line that goes on past the edge still runs under
       them. An empty text is as tall as the corner, for the button to be in
       it. */
    min-height: var(--wrap-corner);
    padding-right: var(--wrap-strip);
    scroll-padding-right: var(--wrap-strip);
  }

  /* The same read and edited, so that Edit moves no line. The spaces at a
     line's end keep their room, for the caret to go after them, and a word
     longer than a line breaks, so that nothing scrolls sideways. */
  .text.wrap {
    overflow-wrap: anywhere;
    white-space: break-spaces;
  }

  /* While it is edited, only its colours change, to those of the app's text
     fields: no size, no space. The ring stays for the whole edit, wherever
     the focus is, and inside the box, as the head covers no more. */
  .text.editing {
    border-color: transparent;
    outline: 2px solid var(--focus);
    outline-offset: -2px;
    background: var(--surface);
    cursor: text;

    /* The page doesn't anchor its scroll position to a text being edited. A
       line end put in splits the text node, and a browser that anchors to
       the half after the caret throws the text up the window: at Enter, at
       a paste of several lines, and when either is undone. */
    overflow-anchor: none;
  }

  /* The text begins where Word wrap's corner does: the corner takes no room
     of its own, and neither does the gap after it. */
  .corner + .text {
    margin-top: calc(-1 * (var(--wrap-corner) + var(--space-4)));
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
