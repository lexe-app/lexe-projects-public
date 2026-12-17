<script lang="ts">
import { type Snippet, tick } from "svelte";
import { prefersReducedMotion } from "svelte/motion";
import type {
  Client,
  ErrorView,
  FileEntryView,
  FolderState,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import {
  filesPath,
  followLink,
  navigate,
  type Route,
} from "../lib/router.svelte";
import { connected, dispatch, views } from "../lib/views.svelte";
import { cantReach, homeIcon, homeStatus, pairShown } from "../main/homes";
import PairForm from "../main/PairForm.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import Menu from "../ui/Menu.svelte";
import Spinner from "../ui/Spinner.svelte";
import {
  badName,
  baseName,
  childPath,
  copyNotice,
  crumbs,
  formatSize,
  unreachable,
} from "./files";
import NameField from "./NameField.svelte";
import OpenFile from "./OpenFile.svelte";
import TransferList from "./TransferList.svelte";
import { changed, startDownload, upload } from "./transfers.svelte";

/**
 * A home's files: the folder the address names, its path as links up, and
 * what it holds, folders first; or the file the address names, in the
 * list's place. Read live from the home's computer, while its session is
 * open: a home out of reach says so, and offers its wake or pairing, as the
 * sidebar does, over what this device has of the folder or file, if it has
 * it. A home that takes the calls that change files offers to upload, make a
 * folder, and download, rename or delete each entry.
 */
let {
  route,
  menuButton,
}: {
  route: Extract<Route, { page: "files" }>;
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
} = $props();

/** The home where new chats go, which `/files` shows. */
const newChats = $derived<HomeView | undefined>(
  views.homes.find((h) => h.selected) ?? views.homes[0],
);
/** The home the address names, or where new chats go. */
const home = $derived(
  route.home === null
    ? newChats
    : views.homes.find((h) => h.id === route.home),
);
const homeId = $derived(home?.id);
const path = $derived(route.path);
const filePath = $derived(route.file);
const folder = $derived(home?.files.folder ?? null);
/** The folder as its home resolved it, once listed, else as asked. */
const shownPath = $derived(folder?.path ?? path);
const parts = $derived(
  home ? crumbs(home.name, shownPath, folder?.share ?? null) : [],
);
/** Why the home's files can't show now. */
const notice = $derived(home ? unreachable(home, views.credits) : null);
/**
 * What shows of the folder or file as this device has it, while what its
 * home has isn't known, and the words of the bar over it, in the notice's
 * place.
 */
const copy = $derived(
  filePath === null ? folder?.copy : home?.files.file?.copy,
);
const copyWords = $derived(
  home && copy ? copyNotice(home, views.credits, copy.matched_at) : null,
);
/** Whether the folder shows from a copy, its home out of reach. */
const fromCopy = $derived(!!notice && !!folder?.copy);
/** The notice's heading, for a home the client can't reach. */
const away = $derived(home && cantReach(home));
const action = $derived(home && homeStatus(home, views.credits).action);
const id = $props.id();
let page = $state<HTMLElement>();
let head = $state<HTMLElement>();
let where = $state<HTMLElement>();
/** Whether the page has scrolled its head away, its path then at the top. */
let scrolled = $state(false);
/** The home whose pairing form was asked for. */
let pairing = $state<string>();
const pairFormShown = $derived(!!home && pairShown(home, pairing === home.id));
let pairBox = $state<HTMLElement>();

/** The folder's listing as it was, shown while it's listed again. */
let kept = $state<Extract<FolderState, { kind: "listed" }>>();
const listing = $derived(
  folder?.state.kind === "listed"
    ? folder.state
    : folder?.state.kind === "loading"
      ? kept
      : undefined,
);
/** Whether the folder's hidden entries show, for the page's life. */
let showHidden = $state(false);
const hiddenCount = $derived(
  listing?.entries.filter((entry) => entry.hidden).length ?? 0,
);
const entries = $derived(
  listing?.entries.filter((entry) => showHidden || !entry.hidden) ?? [],
);
/**
 * Whether the folder shown takes calls: listed, while its home's session is
 * open, from a home that takes them.
 */
const callable = $derived(
  !!home?.files.changes_files && !notice && filePath === null && !!listing,
);
/** Whether the folder shown can be changed: a computer may share it to read. */
const changeable = $derived(callable && !listing?.read_only);
/** Whether the folder shown is the list of the folders a computer shares. */
const shares = $derived(home?.kind === "machine" && shownPath === "");
/** Whether `entry` has a menu: to download a file, or to change it. */
const hasMenu = (entry: FileEntryView) =>
  callable && (changeable || entry.kind === "file");
/** The name being written in place: a new folder's, or an entry's new one. */
let naming = $state<{ kind: "folder" } | { kind: "rename"; entry: string }>();
/** Why the last change failed. */
let problem = $state<string>();
/** Whether files are dragged over the folder. */
let dragging = $state(false);
let picker = $state<HTMLInputElement>();
let list = $state<HTMLElement>();

// What the address names, asked of the core as it changes: each listing
// and read is fresh, and what the last folder showed goes.
$effect(() => {
  if (!homeId) return;
  dispatch({ kind: "list_files", home: homeId, path });
  kept = undefined;
  naming = undefined;
  problem = undefined;
});
$effect(() => {
  if (!homeId) return;
  if (filePath === null) dispatch({ kind: "close_file", home: homeId });
  else dispatch({ kind: "read_file", home: homeId, path: filePath });
});

// The folder shown, listed again once an upload changed it.
let uploadsSeen = changed.count;
$effect(() => {
  if (changed.count === uploadsSeen) return;
  uploadsSeen = changed.count;
  if (changed.home === homeId && changed.folder === shownPath) relist();
});

function relist() {
  if (!homeId) return;
  if (folder?.state.kind === "listed") kept = folder.state;
  dispatch({ kind: "list_files", home: homeId, path });
}

function reread() {
  if (homeId && filePath !== null) {
    dispatch({ kind: "read_file", home: homeId, path: filePath });
  }
}

function refresh() {
  if (filePath === null) relist();
  else reread();
}

/** Follows a link to `to`, then focuses where it went. */
async function go(e: MouseEvent, to: string) {
  if (followLink(e, to)) await focusHere();
}

/**
 * Scrolls up, and focuses the path's last crumb, which says where the page
 * now is.
 */
async function focusHere(behavior: ScrollBehavior = "instant") {
  await tick();
  page?.scrollTo({ top: 0, behavior });
  where
    ?.querySelector<HTMLElement>("[aria-current='page']")
    ?.focus({ preventScroll: true });
}

/** Goes back to the top, where the button pressed for it hides. */
function toTop() {
  focusHere(prefersReducedMotion.current ? "instant" : "smooth");
}

/** Uploads `files` into the folder shown. */
function uploadAll(files: File[]) {
  if (!homeId || !listing || !files.length) return;
  upload(homeId, shownPath, files, listing.entries);
}

/** Whether `e` drags files, which the folder shown takes. */
function draggingFiles(e: DragEvent): boolean {
  return changeable && !!e.dataTransfer?.types.includes("Files");
}

function ondragover(e: DragEvent) {
  if (!draggingFiles(e)) return;
  e.preventDefault();
  dragging = true;
}

function ondrop(e: DragEvent) {
  if (!draggingFiles(e)) return;
  e.preventDefault();
  dragging = false;
  const items = [...(e.dataTransfer?.items ?? [])];
  const folders = items.filter((i) => i.webkitGetAsEntry?.()?.isDirectory);
  if (folders.length) problem = "Only files upload here, not folders.";
  const files = items
    .filter((i) => i.kind === "file" && !folders.includes(i))
    .map((i) => i.getAsFile())
    .filter((f) => f !== null);
  uploadAll(files);
}

/**
 * Asks the home's computer for a change, with `call`, then lists the folder
 * again; a refusal shows.
 */
async function change(call: (client: Client, home: string) => Promise<void>) {
  if (!homeId) return;
  problem = undefined;
  try {
    await call(await connected(), homeId);
  } catch (e) {
    problem = (e as ErrorView).message;
  }
  relist();
}

/**
 * Ends writing a name, and makes a folder of `name` or renames the entry to
 * it, given one; then focuses where the name was asked.
 */
async function named(name: string | null) {
  const was = naming;
  naming = undefined;
  const why = name && badName(name);
  if (why) problem = why;
  else if (name && was) {
    const to = childPath(shownPath, name);
    change((client, home) =>
      was.kind === "folder"
        ? client.makeFolder(home, to)
        : client.renameFile(home, childPath(shownPath, was.entry), to),
    );
  }
  await tick();
  const back =
    was?.kind === "rename"
      ? [...(list?.querySelectorAll<HTMLElement>("[data-entry]") ?? [])].find(
          (e) => e.dataset.entry === was.entry,
        )
      : document.getElementById(`${id}-new-folder`);
  back?.focus();
}

/** Deletes `entry`, once the user confirms. */
async function remove(entry: FileEntryView) {
  const recursive = entry.kind === "dir";
  const ok = await confirmDialog({
    title: recursive
      ? `Delete ${entry.name} and everything in it?`
      : `Delete ${entry.name}?`,
    body: "It can't be brought back.",
    confirmLabel: "Delete",
  });
  const at = childPath(shownPath, entry.name);
  if (ok) change((client, home) => client.removeFile(home, at, recursive));
}

/** Shows the home's pairing form, its code's field focused. */
async function pair() {
  pairing = homeId;
  await tick();
  pairBox?.querySelector("input")?.focus();
}
</script>

<!-- Back and Forward focus where they went, as the page's links do. -->
<svelte:window onpopstate={() => focusHere()} />

<!-- Why the home's files can't be asked of it, in `words`, and what mends
it. -->
{#snippet homeNote(home: HomeView, words: string)}
  <div class="callout" role="note">
    <Icon name={homeIcon(home)} size={16} />
    <p>
      {#if away}<span class="title">{away.label}</span>{/if}
      {words}
    </p>
    {#if action?.kind === "wake"}
      <button
        type="button"
        class="secondary sm"
        onclick={() => dispatch({ kind: "wake", home: home.id })}
      >
        {action.label}
      </button>
    {:else if action?.kind === "credits"}
      <a href="/credits" onclick={(e) => followLink(e, "/credits")}>
        See your credit
      </a>
    {:else if home.state.kind === "unpaired" && !pairFormShown}
      <button type="button" class="secondary sm" onclick={pair}>
        Pair this device
      </button>
    {/if}
  </div>
{/snippet}

<div
  class="files"
  bind:this={page}
  onscroll={(e) =>
    (scrolled = e.currentTarget.scrollTop > (head?.offsetHeight ?? 0))}
>
  <header class="files-head" bind:this={head}>
    {@render menuButton?.()}
    <h1>Files</h1>
    {#if home && views.homes.length > 1}
      <select
        class="home-pick"
        aria-label="Home"
        value={home.id}
        onchange={(e) => navigate(filesPath(e.currentTarget.value))}
      >
        {#each views.homes as each (each.id)}
          <option value={each.id}>{each.name}</option>
        {/each}
      </select>
    {/if}
    {#if home && (!notice || copy)}
      <div class="head-actions">
        {#if changeable}
          <button
            id="{id}-new-folder"
            type="button"
            class="ghost sm"
            onclick={() => (naming = { kind: "folder" })}
          >
            <Icon name="folder-plus" size={16} />
            <span class="label">New folder</span>
          </button>
          <button
            type="button"
            class="secondary sm"
            onclick={() => picker?.click()}
          >
            <Icon name="upload" size={16} />
            <span class="label">Upload</span>
          </button>
          <input
            bind:this={picker}
            type="file"
            multiple
            hidden
            onchange={(e) => {
              uploadAll([...(e.currentTarget.files ?? [])]);
              e.currentTarget.value = "";
            }}
          />
        {/if}
        {#if hiddenCount && filePath === null}
          <button
            type="button"
            class="ghost sm"
            onclick={() => (showHidden = !showHidden)}
          >
            <Icon name={showHidden ? "eye-off" : "eye"} size={16} />
            <span class="label">
              {showHidden ? "Hide hidden" : `Show hidden (${hiddenCount})`}
            </span>
          </button>
        {/if}
        {#if !notice}
          <button
            type="button"
            class="ghost icon"
            aria-label="Refresh"
            title="Refresh"
            onclick={refresh}
          >
            <Icon name="refresh" size={18} />
          </button>
        {/if}
      </div>
    {/if}
  </header>

  {#if home}
    <!-- Stays at the top as the rest scrolls, so that a long file or folder
    can be left from anywhere in it. -->
    <div class={["path-bar", scrolled && "scrolled"]}>
    <nav class="crumbs" aria-label="Folder path" bind:this={where}>
      <ol>
        {#each parts as part, i (part.path)}
          {@const here = i === parts.length - 1 && filePath === null}
          {@const to = filesPath(home.id, part.path)}
          <li>
            {#if here}
              <span aria-current="page" tabindex="-1">{part.label}</span>
            {:else}
              <a href={to} onclick={(e) => go(e, to)}>{part.label}</a>
            {/if}
          </li>
        {/each}
        {#if filePath !== null}
          <li>
            <span aria-current="page" tabindex="-1">
              {baseName(filePath)}
            </span>
          </li>
        {/if}
      </ol>
    </nav>
      <button type="button" class="link to-top" onclick={toTop}>
        Back to top
      </button>
    </div>
  {/if}

  <div class="sections">
    {#if !home}
      {#if newChats}
        <p class="none">There's no such home.</p>
        <a
          class="back"
          href={filesPath(null)}
          onclick={(e) => go(e, filesPath(null))}
        >
          See {newChats.name}'s files
        </a>
      {:else}
        <p class="none">Loading your homes</p>
      {/if}
    {:else}
      <TransferList />
      {#if problem}
        <div class="callout bad" role="alert">
          <Icon name="alert" size={16} />
          <p>{problem}</p>
          <button
            type="button"
            class="ghost sm"
            onclick={() => (problem = undefined)}
          >
            Dismiss
          </button>
        </div>
      {/if}

      {#if copyWords}
        {@render homeNote(home, copyWords)}
      {/if}
      {#if notice && !copyWords}
        {@render homeNote(home, notice)}
        {#if pairFormShown}
          <div class="pair" bind:this={pairBox}><PairForm {home} /></div>
        {/if}
      {:else if filePath !== null}
        {@const newer = home.files.file?.newer}
        {#if newer === "changed"}
          <div class="callout" role="status">
            <Icon name="refresh" size={16} />
            <p>This file has changed.</p>
            <button type="button" class="secondary sm" onclick={reread}>
              Show new version
            </button>
          </div>
        {:else if newer === "gone"}
          <div class="callout warn" role="status">
            <Icon name="alert" size={16} />
            <p>This file is no longer there.</p>
          </div>
        {/if}
        <OpenFile
          {home}
          name={baseName(filePath)}
          file={home.files.file}
          onretry={reread}
        />
        <a
          class="back"
          href={filesPath(home.id, shownPath)}
          onclick={(e) => go(e, filesPath(home.id, shownPath))}
        >
          <Icon name="chevron-left" size={16} /> Back to {parts.at(-1)?.label}
        </a>
      {:else if folder?.state.kind === "failed"}
        <div class="callout bad">
          <Icon name="alert" size={16} />
          <p>{folder.state.why}</p>
          <button type="button" class="secondary sm" onclick={relist}>
            Try again
          </button>
        </div>
      {:else if !listing}
        <p class="loading" aria-busy="true"><Spinner size={16} /> Loading</p>
      {:else}
        <!-- Dropping files is a shortcut for Upload, which the keyboard
        reaches. -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <!-- biome-ignore lint/a11y/noStaticElementInteractions: as above. -->
        <div
          class={["folder", dragging && "dragging"]}
          {ondragover}
          ondragleave={(e) => {
            const to = e.relatedTarget as Node | null;
            if (!e.currentTarget.contains(to)) dragging = false;
          }}
          {ondrop}
        >
          <!-- Whether it does is known only while its session is open. -->
          {#if !home.files.changes_files && !notice}
            <p class="none">
              This computer needs an update before files can be changed
              there.
            </p>
          {/if}
          {#if entries.length || naming?.kind === "folder"}
            <ul
              class="entries"
              aria-label="In {parts.at(-1)?.label}"
              bind:this={list}
            >
              {#if naming?.kind === "folder"}
                <li>
                  <span class="entry">
                    <Icon name="folder" size={16} />
                    <NameField label="New folder's name" ondone={named} />
                  </span>
                </li>
              {/if}
              {#each entries as entry (entry.name)}
                {@const at = childPath(shownPath, entry.name)}
                {@const to =
                  entry.kind === "dir"
                    ? filesPath(home.id, at)
                    : filesPath(home.id, shownPath, at)}
                {@const icon = entry.kind === "dir" ? "folder" : "file"}
                {@const renaming =
                  naming?.kind === "rename" && naming.entry === entry.name}
                <li>
                  {#if renaming}
                    <span class="entry">
                      <Icon name={icon} size={16} />
                      <NameField
                        label="New name for {entry.name}"
                        value={entry.name}
                        ondone={named}
                      />
                    </span>
                  {:else if entry.kind === "other"}
                    <span class="entry other" data-entry={entry.name}>
                      <Icon name="file" size={16} />
                      <span class="name">{entry.name}</span>
                      <span class="detail">Can't be opened here</span>
                    </span>
                  {:else if fromCopy && !entry.kept}
                    {@const why = `Wake ${home.name} to open it.`}
                    <span
                      class="entry unkept"
                      data-entry={entry.name}
                      title={why}
                    >
                      <Icon name={icon} size={16} />
                      <span class="name">{entry.name}</span>
                      {#if entry.size !== null}
                        <span class="detail">{formatSize(entry.size)}</span>
                      {/if}
                      <span class="sr-only">{why}</span>
                    </span>
                  {:else}
                    <a
                      class="entry"
                      href={to}
                      data-entry={entry.name}
                      onclick={(e) => go(e, to)}
                    >
                      <Icon name={icon} size={16} />
                      <span class="name">{entry.name}</span>
                      {#if entry.size !== null}
                        <span class="detail">{formatSize(entry.size)}</span>
                      {/if}
                    </a>
                  {/if}
                  {#if hasMenu(entry) && !renaming}
                    <Menu label="More for {entry.name}">
                      {#if entry.kind === "file"}
                        <button
                          type="button"
                          role="menuitem"
                          onclick={() =>
                            startDownload(home.id, at, entry.size ?? 0)}
                        >
                          <Icon name="download" size={16} /> Download
                        </button>
                      {/if}
                      {#if changeable}
                        <button
                          type="button"
                          role="menuitem"
                          onclick={() =>
                            (naming = { kind: "rename", entry: entry.name })}
                        >
                          <Icon name="pencil" size={16} /> Rename
                        </button>
                        <button
                          type="button"
                          role="menuitem"
                          class="danger"
                          onclick={() => remove(entry)}
                        >
                          <Icon name="trash" size={16} /> Delete
                        </button>
                      {/if}
                    </Menu>
                  {/if}
                </li>
              {/each}
            </ul>
          {:else}
            <p class="none">This folder is empty.</p>
          {/if}
          {#if listing.more}
            <p class="none">This folder holds more files than shown here.</p>
          {/if}
          {#if shares}
            <p class="none">
              The folders this computer shares with the agent. To share
              another, run on it:
              <code>lexebot folders add &lt;folder&gt;</code>
            </p>
          {/if}
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .files {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
  }

  .files-head {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-5);
  }

  .files-head h1 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .home-pick {
    width: auto;
    min-height: 2.25rem;
    margin-left: var(--space-2);
    font-size: var(--fs-sm);
  }

  .head-actions {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    margin-left: auto;
  }

  /* On a phone, the buttons' icons alone, their labels still read. */
  @media (max-width: 479px) {
    .head-actions .label {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }

  .sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    width: 100%;
    max-width: 48rem;
    margin: 0 auto;
    padding: var(--space-2) var(--gutter) var(--space-12);
  }

  /* As wide as the page, its path in line with what is under it. */
  .path-bar {
    position: sticky;
    z-index: 10;
    top: 0;
    display: flex;
    flex: none;
    gap: var(--space-4);
    align-items: baseline;
    padding: var(--space-2)
      max(var(--gutter), calc((100% - 48rem) / 2 + var(--gutter)));
    background: var(--bg);
  }

  .path-bar.scrolled {
    box-shadow: 0 1px var(--border);
  }

  /* Keeps its room while hidden, so that the path wraps alike. */
  .to-top {
    flex: none;
    margin: calc(-1 * var(--space-2)) 0 calc(-1 * var(--space-2)) auto;
    padding: var(--space-2) 0;
    font-size: var(--fs-sm);
    text-decoration: none;
    visibility: hidden;
  }

  .to-top:hover {
    text-decoration: underline;
  }

  .scrolled .to-top {
    visibility: visible;
  }

  .crumbs {
    min-width: 0;
  }

  .crumbs ol {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    align-items: center;
    margin: 0;
    padding: 0;
    font-size: var(--fs-sm);
    list-style: none;
  }

  .crumbs li {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  /* A separator, with no text for a screen reader to read. */
  .crumbs li + li::before {
    color: var(--text-muted);
    /* For a browser that doesn't take the empty text after the slash. */
    content: "›";
    /* biome-ignore lint/suspicious/noDuplicateProperties: as above. */
    content: "›" / "";
  }

  .crumbs a {
    color: var(--accent);
    text-decoration: none;
  }

  .crumbs a:hover {
    text-decoration: underline;
  }

  .crumbs [aria-current="page"] {
    color: var(--text-strong);
    font-weight: var(--fw-label);
    outline: none;
  }

  .entries {
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    list-style: none;
  }

  .folder {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    border-radius: var(--radius-lg);
  }

  .folder.dragging {
    outline: 2px dashed var(--accent);
    outline-offset: var(--space-1);
  }

  /* An entry, then its ⋯. */
  .entries li {
    display: flex;
    align-items: center;
    padding-right: var(--space-2);
  }

  .entries li + li {
    border-top: 1px solid var(--border);
  }

  .entries li:has(> a.entry:hover) {
    background: var(--surface-2);
  }

  .entries li:first-child {
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
  }

  .entries li:last-child {
    border-radius: 0 0 var(--radius-lg) var(--radius-lg);
  }

  .entries li:only-child {
    border-radius: var(--radius-lg);
  }

  .entry {
    display: flex;
    flex: 1;
    gap: var(--space-3);
    align-items: center;
    min-width: 0;
    min-height: 3rem;
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-4);
    border-radius: inherit;
    color: var(--text);
    text-decoration: none;
  }

  a.entry:focus-visible {
    outline-offset: -2px;
  }

  .entry > :global(svg) {
    flex: none;
    color: var(--text-muted);
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-strong);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .entry.other .name,
  .entry.unkept .name {
    color: var(--text-muted);
  }

  /* Greyed out: no copy of it opens until its home is awake. */
  .entry.unkept {
    opacity: 0.6;
  }

  /* A file's size, or why an entry can't be opened. */
  .detail {
    flex: none;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
  }

  .loading {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-muted);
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

  .callout .title {
    display: block;
    font-weight: var(--fw-strong);
  }

  .callout a {
    font-weight: var(--fw-strong);
  }

  .pair {
    max-width: 24rem;
  }

  .back {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    align-self: flex-start;
    color: var(--accent);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
    text-decoration: none;
  }
</style>
