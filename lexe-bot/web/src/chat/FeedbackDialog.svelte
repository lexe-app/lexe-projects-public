<script lang="ts">
import { onMount } from "svelte";
import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { connected } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { toast } from "../ui/toast.svelte";
import {
  FEEDBACK,
  MAX_PICTURES,
  type OfferedChat,
  PICTURE_TYPES,
} from "./feedback";

/**
 * A modal dialog that sends Lexe feedback: what the person writes, the
 * screenshots they add by its button, a paste or a drop, and `chat` if they
 * tick it. A failure says why and keeps all it held; once sent, it closes
 * and a toast says so. It opens on mount and calls `onclose` once closed, by
 * Cancel, Escape, a click outside or Back, none of which closes it while it
 * sends.
 */
let { chat, onclose }: { chat: OfferedChat | null; onclose: () => void } =
  $props();

/** A screenshot added, with the URL its thumbnail shows. */
interface Picture {
  file: File;
  url: string;
}

const id = $props.id();
let dialog: HTMLDialogElement;
let picker: HTMLInputElement;
let text = $state("");
let pictures = $state<Picture[]>([]);
let include = $state(false);
let sending = $state(false);
/** Why the last send failed, or why files weren't added. */
let failed = $state("");
const empty = $derived(!text.trim() && !pictures.length);

onMount(() => {
  dialog.showModal();
  return () => {
    for (const picture of pictures) URL.revokeObjectURL(picture.url);
  };
});

/** Adds the pictures of `files`, up to the most a feedback holds. */
function add(files: File[]) {
  const added = files.filter((file) => PICTURE_TYPES.includes(file.type));
  const room = MAX_PICTURES - pictures.length;
  if (added.length > room) failed = FEEDBACK.tooMany;
  else if (added.length < files.length) failed = FEEDBACK.notPicture;
  else failed = "";
  for (const file of added.slice(0, room)) {
    pictures.push({ file, url: URL.createObjectURL(file) });
  }
}

function remove(index: number) {
  URL.revokeObjectURL(pictures[index].url);
  pictures.splice(index, 1);
}

function onpick() {
  add([...(picker.files ?? [])]);
  // So that picking the same file again still counts.
  picker.value = "";
}

function onpaste(e: ClipboardEvent) {
  const data = e.clipboardData;
  // Text pastes as text, even beside a picture of it, as Office copies it.
  if (sending || !data?.files.length || data.types.includes("text/plain")) {
    return;
  }
  e.preventDefault();
  add([...data.files]);
}

function draggingFiles(e: DragEvent): boolean {
  return !!e.dataTransfer?.types.includes("Files");
}

function ondragover(e: DragEvent) {
  // Else the browser opens a file dropped here in place of the page.
  if (draggingFiles(e)) e.preventDefault();
}

function ondrop(e: DragEvent) {
  if (!draggingFiles(e)) return;
  e.preventDefault();
  if (!sending) add([...e.dataTransfer!.files]);
}

async function send() {
  if (sending || empty) return;
  sending = true;
  failed = "";
  try {
    const sent = await Promise.all(
      pictures.map(async ({ file }) => ({
        name: file.name,
        mediaType: file.type,
        data: new Uint8Array(await file.arrayBuffer()),
      })),
    );
    const client = await connected();
    await client.sendFeedback(text, sent, include ? chat?.id : undefined);
    dialog.close();
    toast({ message: FEEDBACK.sent, tone: "success" });
  } catch (e) {
    failed = (e as ErrorView).message;
  } finally {
    sending = false;
  }
}

function close() {
  if (!sending) dialog.close();
}

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog) close();
}
</script>

<svelte:window onpopstate={close} />

<!-- The click is on the backdrop; Escape closes a dialog by itself. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  aria-labelledby="{id}-title"
  onclick={closeOnBackdrop}
  oncancel={(e) => sending && e.preventDefault()}
  {onpaste}
  {ondragover}
  {ondrop}
  {onclose}
>
  <!-- Enter in the field starts a line, so sending takes the button. -->
  <form class="panel" onsubmit={(e) => e.preventDefault()}>
    <h2 id="{id}-title">{FEEDBACK.title}</h2>
    <div class="field">
      <label for="{id}-text">{FEEDBACK.label}</label>
      <textarea
        id="{id}-text"
        rows="6"
        placeholder={FEEDBACK.placeholder}
        disabled={sending}
        bind:value={text}
      ></textarea>
    </div>

    <div class="pictures">
      <div class="add">
        <button
          type="button"
          class="secondary sm"
          disabled={sending || pictures.length >= MAX_PICTURES}
          onclick={() => picker.click()}
        >
          {FEEDBACK.add}
        </button>
        {#if pictures.length}
          <span class="muted">{FEEDBACK.count(pictures.length)}</span>
        {/if}
        <input
          type="file"
          accept={PICTURE_TYPES.join(",")}
          multiple
          hidden
          bind:this={picker}
          onchange={onpick}
        />
      </div>
      {#if pictures.length}
        <ul>
          {#each pictures as picture, index (picture.url)}
            <li>
              <img src={picture.url} alt={picture.file.name} />
              <button
                type="button"
                class="secondary icon sm"
                aria-label={FEEDBACK.remove(picture.file.name)}
                disabled={sending}
                onclick={() => remove(index)}
              >
                <Icon name="x" size={14} />
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>

    {#if chat}
      <div class="include">
        <label class="check">
          <input type="checkbox" disabled={sending} bind:checked={include} />
          {FEEDBACK.include(chat.title)}
        </label>
        {#if include}<p>{FEEDBACK.included}</p>{/if}
      </div>
    {/if}

    <p class="muted small">{FEEDBACK.foot}</p>
    {#if failed}<p class="error-text" role="alert">{failed}</p>{/if}
    <div class="buttons">
      <button type="button" class="ghost" disabled={sending} onclick={close}>
        {FEEDBACK.cancel}
      </button>
      <!-- Busy, not disabled, so that focus stays on it while it sends. -->
      <button
        type="button"
        disabled={empty}
        aria-disabled={sending}
        onclick={send}
      >
        {#if sending}<Spinner size={14} />{/if}
        {sending ? FEEDBACK.sending : FEEDBACK.send}
      </button>
    </div>
  </form>
</dialog>

<style>
  /* app.css styles `dialog`; the padding moves inside, so a click on the
   * dialog element itself is a click on the backdrop. */
  dialog {
    padding: 0;
  }

  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-6);
  }

  p {
    margin: 0;
  }

  textarea {
    resize: vertical;
  }

  .pictures {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .add {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    font-size: var(--fs-sm);
  }

  ul {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    position: relative;
  }

  img {
    display: block;
    width: 4rem;
    height: 4rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    object-fit: cover;
  }

  /* Its remove button, over the thumbnail's corner. */
  li button {
    position: absolute;
    top: calc(-1 * var(--space-2));
    right: calc(-1 * var(--space-2));
    width: 1.5rem;
    height: 1.5rem;
    border-radius: var(--radius-pill);
    background: var(--surface);
  }

  .include {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  /* Under the box's words, past the box. */
  .include p {
    padding-left: calc(1.125rem + var(--space-3));
    font-size: var(--fs-sm);
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
    margin-top: var(--space-2);
  }

  @media (max-width: 639px) {
    .buttons button {
      flex: 1;
      height: 2.75rem;
    }
  }
</style>
