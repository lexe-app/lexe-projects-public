<script lang="ts">
import { type Snippet, tick } from "svelte";
import { prefersReducedMotion } from "svelte/motion";
import type {
  Client,
  ErrorView,
  FileEntryView,
  FolderState,
  HomeView,
  TrashEntryView,
  TrashState,
} from "../../wasm/lexe_bot_wasm.js";
import { trashNote } from "../lib/client";
import { when } from "../lib/format";
import {
  type FilesPlace,
  folderPlace,
  followLink,
  plainClick,
} from "../lib/router.svelte";
import { connected, dispatch, sharedLinks, views } from "../lib/views.svelte";
import { cantReach, homeIcon, homeStatus, pairShown } from "../main/homes";
import PairForm from "../main/PairForm.svelte";
import { openSettings, settingsDestination } from "../settings/open";
import { SHARED_LINKS_TITLE } from "../settings/sections";
import CopyLink from "../ui/CopyLink.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import Menu from "../ui/Menu.svelte";
import Select from "../ui/Select.svelte";
import Spinner from "../ui/Spinner.svelte";
import { toast } from "../ui/toast.svelte";
import { discardChanges, edits, refocus, stillSaving } from "./edit.svelte";
import {
  badName,
  baseName,
  childPath,
  copyNotice,
  crumbs,
  formatSize,
  isEditable,
  pageCount,
  pageEntries,
  parentPath,
  pathWords,
  unreachable,
} from "./files";
import NameField from "./NameField.svelte";
import OpenFile from "./OpenFile.svelte";
import Pager from "./Pager.svelte";
import TransferList from "./TransferList.svelte";
import {
  changed,
  folderChanged,
  startDownload,
  upload,
} from "./transfers.svelte";

/**
 * A home's files: the folder its place names, its path as links up, and
 * what it holds, folders first, a page of 100 at a time, the page the place
 * names; or the file the place names, or the home's Trash, in the list's
 * place. Read live from the home's computer, while its session is open: a
 * home out of reach says so, and offers its wake or pairing, as the sidebar
 * does, over what this device has of the folder or file, if it has it. A
 * home that takes the calls that change files offers to upload, make a
 * folder, and download, rename or delete each entry. A delete where the
 * folder has a Trash moves the entry there, from which it can be put back.
 *
 * Its place is its owner's: each move asks the owner for another.
 */
let {
  place,
  go,
  href,
  guardLeaving,
  back = null,
  headingLevel = 1,
  pickHome = true,
  menuButton,
}: {
  place: FilesPlace;
  /** Moves it to `place`. */
  go: (place: FilesPlace) => void;
  /** The address of `place`, which a link there opens in a new tab. */
  href: (place: FilesPlace) => string;
  /**
   * Has `ask` asked before it moves or goes, until unset, while edits that
   * aren't saved may be lost.
   */
  guardLeaving: (ask: (() => Promise<boolean>) | null) => void;
  /**
   * The in-app path of the chat that linked here, which its ways back lead
   * to.
   */
  back?: string | null;
  /** The level of its heading. */
  headingLevel?: 1 | 2;
  /** Whether it offers to show another home, where there are several. */
  pickHome?: boolean;
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
} = $props();

/** The home where new chats go, which a place of no home shows. */
const newChats = $derived<HomeView | undefined>(
  views.homes.find((h) => h.selected) ?? views.homes[0],
);
/** The home of the file being edited, unless the place names another. */
const editedHome = $derived(
  edits.home && (place.home ?? edits.home.id) === edits.home.id
    ? edits.home
    : null,
);
/**
 * The home the place names, or where new chats go. While a file is edited,
 * its home, though it has left the account or new chats go elsewhere by now.
 */
const home = $derived.by<HomeView | undefined>(() => {
  const id = editedHome?.id ?? place.home;
  if (id === null) return newChats;
  return views.homes.find((h) => h.id === id) ?? editedHome ?? undefined;
});
const homeId = $derived(home?.id);
const path = $derived(place.path);
const filePath = $derived(place.file);
/** Whether the home's Trash shows, in the folder's place. */
const trashShown = $derived(place.trash);
/**
 * The home's open file, if it is this browser's own: the one its place
 * names, read for it, not a page that a chat opened.
 */
const ownFile = $derived.by(() => {
  const shown = home?.files.file;
  return shown?.asked_path === filePath && !shown.page_chat ? shown : null;
});
const folder = $derived(home?.files.folder ?? null);
/** The folder as its home resolved it, once listed, else as asked. */
const shownPath = $derived(folder?.path ?? path);
const parts = $derived(
  home ? crumbs(home.name, shownPath, folder?.share ?? null) : [],
);
/**
 * What the path ends in past its folder, and the folder's crumbs before it:
 * the Trash, after the home's alone, or the file open.
 */
const leaf = $derived(
  trashShown ? "Trash" : filePath !== null ? baseName(filePath) : null,
);
const crumbsShown = $derived(trashShown ? parts.slice(0, 1) : parts);
/** Why the home's files can't show now. */
const notice = $derived(home ? unreachable(home, views.credits) : null);
/**
 * What shows of the folder or file as this device has it, while what its
 * home has isn't known, and the words of its bar, in the notice's place:
 * over it, or under an open text.
 */
const copy = $derived(
  trashShown ? null : filePath === null ? folder?.copy : ownFile?.copy,
);
const copyWords = $derived(
  home && copy ? copyNotice(home, views.credits, copy.matched_at) : null,
);
/** Whether the folder shows from a copy, its home out of reach. */
const fromCopy = $derived(!!notice && !!folder?.copy);
/** The notice's heading, for a home the client can't reach. */
const away = $derived(home && cantReach(home));
const action = $derived(home && homeStatus(home, views.credits).action);
/** Whether the notice shows in the place of the folder, file or Trash. */
const noticeOnly = $derived(!!notice && !copyWords && !editedHome);
/** Whether the open file shows as text or is edited: no bar may move it. */
const asText = $derived(
  !!editedHome ||
    (filePath !== null &&
      !noticeOnly &&
      ownFile?.state.kind === "text" &&
      isEditable(ownFile.name)),
);
/** What the bars under an open text say of its home. */
const textNote = $derived(asText ? (copyWords ?? notice) : null);
/** Whether any bar shows under an open text. */
const noted = $derived(asText && !!(ownFile?.newer || textNote));
let openFile = $state<OpenFile>();
const id = $props.id();
let page = $state<HTMLElement>();
let head = $state<HTMLElement>();
let where = $state<HTMLElement>();
/** Whether the page has scrolled its head away, its path then at the top. */
let scrolled = $state(false);
/** The path bar's height, under which an open file's own head stays. */
let barHeight = $state(0);
/** That head's height, once the open file's is measured. */
let fileHeadHeight = $state(0);
/**
 * The most height that the bars under the open text have had, at the window's
 * bottom. They keep that room while the file is open, as the text would move
 * where the page got shorter, if scrolled to its end.
 */
let noteRoom = $state(0);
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
/** Whether the folder's hidden entries show, for the file browser's life. */
let showHidden = $state(false);
const hiddenCount = $derived(
  listing?.entries.filter((entry) => entry.hidden).length ?? 0,
);
const entries = $derived(
  listing?.entries.filter((entry) => showHidden || !entry.hidden) ?? [],
);
/**
 * How many pages the entries fill, and the one that shows: the place's, or
 * the last if it's past it; or until the folder lists, the place's.
 */
const pages = $derived(pageCount(entries.length));
const pageNumber = $derived(
  listing ? Math.min(place.pageNumber, pages) : place.pageNumber,
);
/** A live folder listing outside Trash. */
const onlineFolder = $derived(
  !notice && filePath === null && !trashShown && !!listing,
);
/** Whether the home accepts file changes and downloads here. */
const callable = $derived(onlineFolder && !!home?.files.changes_files);
/** Whether the home can share a copy of a file here. */
const canShare = $derived(onlineFolder && home?.shares_files);

async function shareFile(home: string, path: string) {
  const ok = await confirmDialog({
    title: `Share ${baseName(path)}?`,
    body: "Anyone with the link can read this copy.",
    confirmLabel: "Share",
    danger: false,
  });
  if (!ok) return;
  dispatch({ kind: "share_file", home, path });
}

/** Whether the folder shown can be changed: a computer may share it to read. */
const changeable = $derived(callable && !listing?.read_only);
/** Whether the folder shown is the list of the folders a computer shares. */
const shares = $derived(home?.kind === "machine" && shownPath === "");
/** Whether the entry has at least one action in More. */
const hasMenu = (entry: FileEntryView) =>
  changeable || (entry.kind === "file" && (callable || canShare));
/** The name being written in place: a new folder's, or an entry's new one. */
let naming = $state<{ kind: "folder" } | { kind: "rename"; entry: string }>();
/** Why the last change failed. */
let problem = $state<string>();
/** Whether files are dragged over the folder. */
let dragging = $state(false);
let picker = $state<HTMLInputElement>();
let list = $state<HTMLElement>();

const trash = $derived(home?.files.trash ?? null);
/** The Trash's listing as it was, shown while it's listed again. */
let keptTrash = $state<Extract<TrashState, { kind: "listed" }>>();
const trashListing = $derived(
  trash?.kind === "listed"
    ? trash
    : trash?.kind === "loading"
      ? keptTrash
      : undefined,
);
/**
 * Whether the page offers the home's Trash: one the home has, while its
 * session is open and a folder shows.
 */
const trashOffered = $derived(
  !!home?.files.has_trash && !notice && filePath === null && !trashShown,
);

// What the place names, asked of the core as it changes: each listing and
// read is fresh, and what the last folder or Trash showed goes.
$effect(() => {
  if (!homeId) return;
  if (trashShown) dispatch({ kind: "list_trash", home: homeId });
  else dispatch({ kind: "list_files", home: homeId, path });
  kept = undefined;
  keptTrash = undefined;
  naming = undefined;
  problem = undefined;
});
$effect(() => {
  if (!homeId) return;
  if (filePath === null) dispatch({ kind: "close_file", home: homeId });
  else dispatch({ kind: "read_file", home: homeId, path: filePath });
});

// Another file's bars start with no room, from before it shows: measured with
// the last one's, they would keep it.
$effect.pre(() => {
  void [homeId, filePath];
  noteRoom = 0;
});

// The folder shown, listed again once a change made elsewhere changed it;
// or the Trash, which an undone delete changes.
let changesSeen = changed.count;
$effect(() => {
  if (changed.count === changesSeen) return;
  changesSeen = changed.count;
  if (changed.home !== homeId) return;
  if (trashShown) relistTrash();
  else if (changed.folder === shownPath) relist();
});

function relist() {
  if (!homeId) return;
  if (folder?.state.kind === "listed") kept = folder.state;
  dispatch({ kind: "list_files", home: homeId, path });
}

/** Lists the folder again, as Refresh does, where a folder shows. */
export function relistFolder() {
  if (filePath === null && !trashShown) relist();
}

/** Lists the Trash again, what it shows kept meanwhile. */
function relistTrash() {
  if (!homeId) return;
  keptTrash = trashListing;
  dispatch({ kind: "list_trash", home: homeId });
}

/** Whether text may be lost if the file browser moves or goes. */
const atStake = $derived(edits.unsaved || edits.saving);

// Edits that aren't saved are asked about before the file browser moves or
// goes: within the app by its own question, which its owner asks, and as the
// tab closes by the web browser's.
$effect(() => {
  if (!atStake) return;
  guardLeaving(mayLeave);
  return () => guardLeaving(null);
});

/**
 * Asks whether the file browser may move or go. An answer that lets it ends
 * the edit, as the place it goes to may be one that keeps the file open, and
 * its editor.
 */
async function mayLeave(): Promise<boolean> {
  const leave = await (edits.saving ? stillSaving() : discardChanges());
  if (leave) openFile?.stop();
  return leave;
}

/** Shows the file as it is now, once any edits may go, but not mid-save. */
async function showNew() {
  if (edits.saving) return;
  if (edits.unsaved && !(await discardChanges())) return;
  openFile?.stop();
  reread();
}

function reread() {
  if (homeId && filePath !== null) {
    dispatch({ kind: "read_file", home: homeId, path: filePath });
  }
}

function refresh() {
  if (trashShown) relistTrash();
  else if (filePath === null) relist();
  else showNew();
}

/**
 * Follows a link to `to` in place, unless a modifier key asks for a new tab,
 * then focuses where it went.
 */
async function follow(e: MouseEvent, to: FilesPlace) {
  if (!plainClick(e)) return;
  e.preventDefault();
  go(to);
  await focusHere();
}

/**
 * Scrolls up, and focuses the path's last crumb, which says where the file
 * browser now is.
 */
export async function focusHere(behavior: ScrollBehavior = "instant") {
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
 * Asks the home's computer for a change, with `call`, then lists again what
 * shows, the folder or the Trash; a refusal shows.
 */
async function change(call: (client: Client, home: string) => Promise<void>) {
  if (!homeId) return;
  problem = undefined;
  try {
    await call(await connected(), homeId);
  } catch (e) {
    problem = (e as ErrorView).message;
  }
  if (trashShown) relistTrash();
  else relist();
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

/** What a delete for good's dialog says of it. */
const FOR_GOOD = "Deleting can't be undone.";

/**
 * Deletes `entry`: to the Trash, with a way to undo it, where the folder
 * has one; else for good, once the user confirms.
 */
async function remove(entry: FileEntryView) {
  const at = childPath(shownPath, entry.name);
  if (folder?.trashes) {
    change(async (client, home) => {
      const { id } = await client.trashFile(home, at);
      toast({
        message: `Moved ${entry.name} to the Trash`,
        tone: "success",
        action: { label: "Undo", run: () => undo(home, id) },
      });
    });
    return;
  }
  const recursive = entry.kind === "dir";
  const ok = await confirmDialog({
    title: recursive
      ? `Delete ${entry.name} and everything in it?`
      : `Delete ${entry.name}?`,
    body: FOR_GOOD,
    confirmLabel: "Delete",
  });
  if (ok) change((client, home) => client.removeFile(home, at, recursive));
}

/**
 * Puts entry `id` of `home`'s Trash back, as a delete's Undo, wherever the
 * page is by then: a page that shows where it went lists it again, and a
 * refusal says why in a toast of its own.
 */
async function undo(home: string, id: string) {
  try {
    const to = await (await connected()).restoreTrash(home, id);
    folderChanged(home, parentPath(to));
  } catch (e) {
    toast({ message: (e as ErrorView).message, tone: "error" });
  }
}

/** Opens the Trash in the folder's place, then focuses where it went. */
async function openTrash() {
  if (!homeId) return;
  go({ ...folderPlace(homeId, shownPath, null, pageNumber), trash: true });
  await focusHere();
}

/**
 * Puts `entry` back from the Trash, then says where it went: under a new
 * name if its own is taken there now.
 */
function putBack(entry: TrashEntryView) {
  const name = home?.name ?? "";
  change(async (client, home) => {
    const to = await client.restoreTrash(home, entry.id);
    toast({ message: `Put back as ${pathWords(name, to)}`, tone: "success" });
  });
}

/** Deletes `entry` from the Trash for good, once the user confirms. */
async function deleteForGood(entry: TrashEntryView) {
  const ok = await confirmDialog({
    title: `Delete ${entry.name} for good?`,
    body: FOR_GOOD,
    confirmLabel: "Delete",
  });
  if (ok) change((client, home) => client.deleteTrash(home, entry.id));
}

/** Deletes all that is in the Trash for good, once the user confirms. */
async function emptyTrash() {
  const ok = await confirmDialog({
    title: "Empty the Trash?",
    body: "Everything in the Trash is deleted for good.",
    confirmLabel: "Empty Trash",
  });
  if (ok) change((client, home) => client.emptyTrash(home));
}

/** Shows the home's pairing form, its code's field focused. */
async function pair() {
  pairing = homeId;
  await tick();
  pairBox?.querySelector("input")?.focus();
}
</script>

<svelte:window
  onbeforeunload={(e) => {
    if (atStake) e.preventDefault();
  }}
/>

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
        onclick={(e) => {
          dispatch({ kind: "wake", home: home.id });
          // The text being edited keeps the focus: this button goes once
          // the home wakes.
          if (editedHome) refocus(e.currentTarget);
        }}
      >
        {action.label}
      </button>
    {:else if action?.kind === "credits"}
      <a href="/credits" onclick={(e) => followLink(e, "/credits")}>
        See your credit
      </a>
    {:else if home.state.kind === "unpaired" && !pairFormShown && !editedHome}
      <!-- The form has no place beside a file being edited. -->
      <button type="button" class="secondary sm" onclick={pair}>
        Pair this device
      </button>
    {/if}
  </div>
{/snippet}

<!-- That the open file is `newer` on its home than what shows. -->
{#snippet newerNote(newer: "changed" | "gone" | null | undefined)}
  {#if newer === "changed"}
    <div class="callout" role="status">
      <Icon name="refresh" size={16} />
      <p>This file has changed.</p>
      <button type="button" class="secondary sm" onclick={showNew}>
        Show new version
      </button>
    </div>
  {:else if newer === "gone"}
    <div class="callout warn" role="status">
      <Icon name="alert" size={16} />
      <p>This file no longer exists.</p>
    </div>
  {/if}
{/snippet}

<!-- The way back to the chat that linked to the file, if one did. -->
{#snippet backToChat()}
  {@const chat = back}
  {#if chat}
    <a class="back" href={chat} onclick={(e) => followLink(e, chat)}>
      <Icon name="chevron-left" size={16} /> Back to chat
    </a>
  {/if}
{/snippet}

<!-- Its narrow rules go by its own width, not the window's. -->
<div class="browser">
  <div
    class="files"
    style:--bar="{barHeight}px"
    style:--file-head={filePath !== null && fileHeadHeight
      ? `${fileHeadHeight}px`
      : null}
    style:--note="{noted ? noteRoom : 0}px"
    bind:this={page}
    onscroll={(e) =>
      (scrolled = e.currentTarget.scrollTop > (head?.offsetHeight ?? 0))}
  >
    <header class="files-head" bind:this={head}>
      {@render menuButton?.()}
      <svelte:element this={`h${headingLevel}`} class="heading">
        Files
      </svelte:element>
      {#if home && pickHome && views.homes.length > 1}
        <!-- It names the home that the page is on, which changes only once the
        page goes there: a question may hold it here. That home may have left
        the account, while a file of it is edited. -->
        <div class="home-pick">
          <Select
            label="Home"
            look="button"
            value={home.id}
            options={views.homes.map(({ id, name }) => ({ value: id, name }))}
            placeholder={home.name}
            onpick={(picked) => go(folderPlace(picked))}
          />
        </div>
      {/if}
      {#if home && (!notice || copy || asText)}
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
          {#if hiddenCount && filePath === null && !trashShown}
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
          {#if trashOffered}
            <button type="button" class="ghost sm" onclick={openTrash}>
              <Icon name="trash" size={16} />
              <span class="label">Trash</span>
            </button>
          {/if}
          <!-- Over a text, it keeps its room while the home is out of reach, so
          that the head stays as tall. -->
          {#if !notice || asText}
            <button
              type="button"
              class={["ghost icon", notice && "away"]}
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
      <div
        class={[
          "path-bar",
          scrolled && "scrolled",
          filePath !== null && "over",
        ]}
        bind:offsetHeight={barHeight}
      >
        <!-- The way back to the chat that linked to the file or folder, if one
        did, whatever shows under it. -->
        {#if back}
          {@const chat = back}
          <a
            class="to-chat"
            href={chat}
            aria-label="Back to chat"
            title="Back to chat"
            onclick={(e) => followLink(e, chat)}
          >
            <Icon name="chevron-left" size={16} />
            <span class="label">Chat</span>
          </a>
        {/if}
      <nav class="crumbs" aria-label="Folder path" bind:this={where}>
        <ol>
          {#each crumbsShown as part, i (part.path)}
            {@const here = i === crumbsShown.length - 1 && leaf === null}
            {@const to = folderPlace(home.id, part.path)}
            <li>
              {#if here}
                <span aria-current="page" tabindex="-1">{part.label}</span>
              {:else}
                <a href={href(to)} onclick={(e) => follow(e, to)}>
                  {part.label}
                </a>
              {/if}
            </li>
          {/each}
          {#if leaf !== null}
            <li>
              <span aria-current="page" tabindex="-1">{leaf}</span>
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
          {@const to = folderPlace(null)}
          <p class="none">There's no such home.</p>
          <a class="back" href={href(to)} onclick={(e) => follow(e, to)}>
            See {newChats.name}'s files
          </a>
        {:else}
          <p class="none">Loading your homes</p>
        {/if}
      {:else}
        <TransferList />
        {@const result = views.dismissedShares.has(home.id)
          ? null
          : home.file_share}
        {#if result?.kind === "sharing"}
          <div class="callout" role="status">
            <Spinner size={16} />
            <p>Sharing {baseName(result.path)}…</p>
          </div>
        {:else if result?.kind === "shared"}
          {@const copy = sharedLinks()?.find((s) => s.id === result.id)}
          {#if copy}
            <div class="callout shared" role="status">
              <p>
                <span class="title">Shared {copy.file_name}</span>
                You can stop sharing in
                <a
                  href={settingsDestination("account", SHARED_LINKS_TITLE)}
                  onclick={(e) =>
                    openSettings(e, "account", { id: SHARED_LINKS_TITLE })}
                  >Shared links</a
                >.
              </p>
              <div class="share-actions">
                <CopyLink share={copy} />
                <button
                  type="button"
                  class="ghost sm"
                  onclick={() => views.dismissedShares.add(home.id)}
                >
                  Dismiss
                </button>
              </div>
            </div>
          {/if}
        {/if}
        {@const failure = result?.kind === "failed" ? result.why : null}
        {#if failure || problem}
          <div class="callout bad" role="alert">
            <Icon name="alert" size={16} />
            <p>{failure ?? problem}</p>
            <button
              type="button"
              class="ghost sm"
              onclick={() => {
                if (failure) views.dismissedShares.add(home.id);
                else problem = undefined;
              }}
            >
              Dismiss
            </button>
          </div>
        {/if}

        {#if copyWords && !asText}
          {@render homeNote(home, copyWords)}
        {/if}
        {#if notice && noticeOnly}
          {@render homeNote(home, notice)}
          {#if pairFormShown}
            <div class="pair" bind:this={pairBox}><PairForm {home} /></div>
          {/if}
        {:else if trashShown}
          {@const up = folderPlace(home.id, path, null, place.pageNumber)}
          {@const backLabel = crumbs(home.name, path).at(-1)?.label}
          <section class="trash" aria-labelledby="{id}-trash">
            <a class="back" href={href(up)} onclick={(e) => follow(e, up)}>
              <Icon name="chevron-left" size={16} /> Back to {backLabel}
            </a>
            <div class="trash-head">
              <div>
                <h2 id="{id}-trash">Trash</h2>
                <p class="none">{trashNote()}</p>
              </div>
              {#if trashListing?.entries.length}
                <button type="button" class="secondary sm" onclick={emptyTrash}>
                  Empty Trash
                </button>
              {/if}
            </div>
            {#if trash?.kind === "failed"}
              <div class="callout bad">
                <Icon name="alert" size={16} />
                <p>{trash.why}</p>
                <button
                  type="button"
                  class="secondary sm"
                  onclick={relistTrash}
                >
                  Try again
                </button>
              </div>
            {:else if !trashListing}
              <p class="loading" aria-busy="true">
                <Spinner size={16} /> Loading
              </p>
            {:else if trashListing.entries.length}
              <!-- An entry is put back or deleted, not opened. -->
              <ul class="entries" aria-label="In the Trash">
                {#each trashListing.entries as entry (entry.id)}
                  <li>
                    <span class="entry">
                      <Icon name={entry.folder ? "folder" : "file"} size={16} />
                      <span class="trashed">
                        <span class="name">{entry.name}</span>
                        <span class="detail">
                          <span class="from">
                            From {pathWords(home.name, entry.from)}
                          </span>
                          <span class="when">
                            Deleted {when(entry.deleted_at)}
                          </span>
                        </span>
                      </span>
                    </span>
                    <Menu label="More for {entry.name}">
                      <button
                        type="button"
                        role="menuitem"
                        onclick={() => putBack(entry)}
                      >
                        <Icon name="rewind" size={16} /> Put back
                      </button>
                      <button
                        type="button"
                        role="menuitem"
                        class="danger"
                        onclick={() => deleteForGood(entry)}
                      >
                        <Icon name="trash" size={16} /> Delete for good
                      </button>
                    </Menu>
                  </li>
                {/each}
              </ul>
            {:else}
              <p class="none">The Trash is empty.</p>
            {/if}
          </section>
        {:else if filePath !== null}
          {@const newer = ownFile?.newer}
          {@const up = folderPlace(home.id, shownPath, null, place.pageNumber)}
          <!-- Over a picture; under text, which it mustn't move. -->
          {#if !asText}{@render newerNote(newer)}{/if}
          {#key `${home.id} ${filePath}`}
            <OpenFile
              {home}
              name={baseName(filePath)}
              file={ownFile}
              onretry={reread}
              onsaved={relist}
              {scrolled}
              bind:headHeight={fileHeadHeight}
              bind:this={openFile}
            />
            {#if noted || noteRoom > 0}
              <div
                class="under-text"
                style:min-height="{noteRoom}px"
                bind:offsetHeight={
                  () => noteRoom,
                  (height) => (noteRoom = Math.max(noteRoom, height))
                }
              >
                {#if noted}
                  {@render newerNote(newer)}
                  {#if textNote}{@render homeNote(home, textNote)}{/if}
                {/if}
              </div>
            {/if}
          {/key}
          <!-- A file opened from a chat leads back to it, as well as up. -->
          <div class="ways-back">
            {@render backToChat()}
            <a class="back" href={href(up)} onclick={(e) => follow(e, up)}>
              <Icon name="chevron-left" size={16} />
              Back to {parts.at(-1)?.label}
            </a>
          </div>
        {:else}
          {#if folder?.state.kind === "failed"}
            <div class="callout bad">
              <Icon name="alert" size={16} />
              <p>{folder.state.why}</p>
              <button type="button" class="secondary sm" onclick={relist}>
                Try again
              </button>
            </div>
          {:else if !listing}
            <p class="loading" aria-busy="true">
              <Spinner size={16} /> Loading
            </p>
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
                  {home.name} needs an update before its files can be changed.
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
                  {#each pageEntries(entries, pageNumber) as entry (entry.name)}
                    {@const at = childPath(shownPath, entry.name)}
                    {@const to =
                      entry.kind === "dir"
                        ? folderPlace(home.id, at)
                        : folderPlace(home.id, shownPath, at, pageNumber)}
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
                        {@const why = `Wake ${home.name} to open the file.`}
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
                          href={href(to)}
                          data-entry={entry.name}
                          onclick={(e) => follow(e, to)}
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
                          {#if entry.kind === "file" && callable}
                            <button
                              type="button"
                              role="menuitem"
                              onclick={() =>
                                startDownload(home.id, at, entry.size ?? 0)}
                            >
                              <Icon name="download" size={16} /> Download
                            </button>
                          {/if}
                          {#if entry.kind === "file" && canShare}
                            <button
                              type="button"
                              role="menuitem"
                              disabled={home.file_share?.kind === "sharing"}
                              onclick={() => shareFile(home.id, at)}
                            >
                              <Icon name="link" size={16} />
                              Share
                            </button>
                          {/if}
                          {#if changeable}
                            <button
                              type="button"
                              role="menuitem"
                              onclick={() =>
                                (naming = {
                                  kind: "rename",
                                  entry: entry.name,
                                })}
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
              {#if pages > 1}
                {@const pageAt = (n: number) =>
                  folderPlace(home.id, shownPath, null, n)}
                <Pager
                  current={pageNumber}
                  count={pages}
                  href={(n) => href(pageAt(n))}
                  go={(e, n) => follow(e, pageAt(n))}
                />
              {/if}
              {#if listing.more && pageNumber === pages}
                <p class="none">
                  This folder holds more files than shown here.
                </p>
              {/if}
              {#if shares}
                <p class="none">
                  {home.name} shares these folders with the agent. To share
                  another folder, run this command on {home.name}:
                  <code>lexebot folders add &lt;folder&gt;</code>
                </p>
              {/if}
            </div>
          {/if}
        {/if}
      {/if}
    </div>
  </div>
</div>

<style>
  /* A length, so that a script reads it in pixels. */
  @property --foot {
    syntax: "<length>";
    inherits: false;
    initial-value: 0px;
  }

  .browser {
    container: files / inline-size;
    height: 100%;
  }

  .files {
    /* Keeps the caret of a text being edited, as it moves, and what gets the
       focus out from under the path and the file's head. The head is 3rem tall
       in one row, and taller where its buttons wrap under its name. */
    scroll-padding-top: calc(var(--bar) + var(--file-head, 3rem));
    /* And above the bars under the text, which are a space off the bottom. */
    --foot: calc(var(--note) + var(--space-4));

    scroll-padding-bottom: var(--foot);
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
  }

  /* These bars stick within that padding, which would have a browser scroll
     the page each time a button in one gets the focus, to no end. Word wrap's
     button sticks below it, and needs none of this. */
  .files:has(
      .path-bar:focus-within,
      .under-text:focus-within,
      :global(.file-head.stays:focus-within)
    ) {
    scroll-padding-block: 0;
  }

  /* Its controls wrap under the title where they don't fit beside it, as on
     a phone. */
  .files-head {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    min-height: 3.5rem;
    padding: var(--space-2) var(--space-5);
  }

  .files-head .heading {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  /* A long name is cut short, to stay on the row of "Files" on a phone. */
  .home-pick {
    min-width: 0;
    max-width: min(14rem, 50cqi);
    margin-left: var(--space-2);
  }

  .head-actions {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    margin-left: auto;
  }

  /* The buttons' icons alone where their labels don't fit on a row beside
     "Files", the labels still read. A tab's head with every button, one of
     them "Show hidden (88)", needs 599px: measure again when a button or a
     label changes. In rem, as the labels grow with the browser's text size. */
  @container files (width < 37.5rem) {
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

  /* An open file's head stays under it, and has the line. */
  .path-bar.over {
    box-shadow: none;
  }

  .away {
    visibility: hidden;
  }

  /* What a file's bars say stays in sight under its text, whose place they
     don't take. */
  .under-text {
    position: sticky;
    z-index: 5;
    bottom: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    justify-content: flex-end;
    /* Its empty room takes no clicks meant for the text under it. */
    pointer-events: none;
  }

  .under-text > :global(.callout) {
    pointer-events: auto;
    border: 1px solid var(--border-strong);
    background: var(--surface);
    box-shadow: var(--shadow-md);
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

  /* The way back to the chat, as tall as the path's first line and in line
     with it, and ruled off from the path. As narrow as a phone, its icon
     alone, as the head's buttons. */
  .to-chat {
    position: relative;
    display: flex;
    flex: none;
    gap: var(--space-1);
    align-items: center;
    align-self: flex-start;
    min-height: 1lh;
    margin-right: var(--space-3);
    /* As much room in its focus ring after the word as before the arrow. */
    padding-right: var(--space-1);
    color: var(--accent);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
    text-decoration: none;
  }

  .to-chat:hover {
    text-decoration: underline;
  }

  /* What takes a tap: from a gutter before the icon, which on a phone is the
     page's edge, to the rule, and 44px tall, the link's line at its middle. */
  .to-chat::before {
    --past-line: calc((1lh - 44px) / 2);

    position: absolute;
    inset: var(--past-line) calc(-1 * var(--space-3)) var(--past-line)
      calc(-1 * var(--gutter));
    content: "";
  }

  /* Once scrolled, no further than the bar's padding: the links and buttons
     that scroll under the bar take their own taps, up to its edge. */
  .scrolled .to-chat::before {
    --past-line: calc(-1 * var(--space-2));
  }

  /* The rule, as tall as a line of the path. */
  .to-chat::after {
    position: absolute;
    top: 0;
    right: calc(-1 * var(--space-3));
    width: 1px;
    height: 1lh;
    background: var(--border);
    content: "";
  }

  @container files (max-width: 479px) {
    .to-chat {
      padding-right: 0;
    }

    /* Larger, as it stands alone, in the room of the 16px one. */
    .to-chat > :global(svg) {
      width: 20px;
      height: 20px;
      margin: -2px;
    }

    .to-chat .label {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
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

  /* An entry's name, over where it was and when it was deleted. */
  .trashed {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .trashed .name {
    flex: none;
  }

  .entry.other .name,
  .entry.unkept .name {
    color: var(--text-muted);
  }

  /* Greyed out: no copy of it opens until its home is awake. */
  .entry.unkept {
    opacity: 0.6;
  }

  /* A file's size, why an entry can't be opened, or where one in the Trash
     was and when it was deleted. */
  .detail {
    flex: none;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
  }

  /* Where it was, then when it was deleted, a dot between them on one line
     and none where the time wraps to a line of its own: the dot hangs in the
     gap before the time, which the row clips at its start. */
  .trashed .detail {
    display: flex;
    flex-wrap: wrap;
    /* About the width of " · " in running text. */
    column-gap: 0.8em;
    overflow: hidden;
  }

  .from {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .when {
    white-space: nowrap;
  }

  .when::before {
    display: inline-block;
    width: 0.8em;
    margin-left: -0.8em;
    content: "·";
    text-align: center;
  }

  .trash {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  /* Its title and how long it keeps things, then Empty Trash. */
  .trash-head {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    justify-content: space-between;
  }

  .trash-head p {
    margin-top: var(--space-1);
    font-size: var(--fs-sm);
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

  .shared {
    flex-wrap: wrap;
  }

  .shared p {
    flex-basis: 16rem;
    overflow-wrap: anywhere;
  }

  .share-actions {
    display: flex;
    gap: var(--space-2);
    align-items: center;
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

  /* Side by side, each whole on a line of its own where they don't fit. */
  .ways-back {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-6);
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
