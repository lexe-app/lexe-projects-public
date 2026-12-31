<script lang="ts">
import { untrack } from "svelte";
import type { ChatView, DrawnOpening } from "../../wasm/lexe_bot_wasm.js";
import { newBot, sendMessage } from "../bots/newBot.svelte";
import { demoBuild } from "../lib/demo";
import { onFree } from "../lib/models";
import { dispatch, setSettings, showDemoReply, views } from "../lib/views.svelte";
import ChatPrivacy from "../privacy/ChatPrivacy.svelte";
import {
  accountControls,
  type ChooseModel,
  LOCK_SWITCH,
  sendHold,
  teeRequired,
  unlockedDefault,
} from "../privacy/controls";
import { openSettings } from "../settings/open";
import { settingsPath } from "../settings/sections";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { drawn, measured } from "./attached";
import {
  composerKey,
  pastedName,
  pastesPastCap,
  placeholder,
} from "./composer";
import { type ComposerFile, draftOf, isImage } from "./drafts.svelte";
import EffortPicker from "./EffortPicker.svelte";
import FileChip from "./FileChip.svelte";
import ModelPicker from "./ModelPicker.svelte";
import { canStop } from "./run";
import StopButton from "./StopButton.svelte";

/**
 * The message box under a chat. It grows with its text; Enter sends and
 * Shift+Enter breaks the line; while a turn runs and the box is empty, Stop
 * takes Send's place. It tells the core of focus, each keystroke and each
 * click in the box, for the core to wake the chat's home and warm its model.
 *
 * Files come in by its button, by a paste of files or of text that would take
 * the message past the core's cap, and by a drop on the chat (`attach`). Each
 * is a chip above the box, or a picture a tile, while it uploads and once it
 * has, and Send waits for them all. The chat's text and files are kept until
 * sent.
 */
let {
  chat,
  opening,
  onsend,
}: {
  chat: ChatView | null;
  opening?: DrawnOpening | null;
  /** Runs after each message it sends. */
  onsend?: () => void;
} = $props();

let textarea: HTMLTextAreaElement;
let picker = $state<HTMLInputElement>();
/** Why each file of the last attach was refused. */
let refused = $state<string[]>([]);

const id = $derived(chat?.id ?? null);
const draft = $derived(draftOf(id));
/** The chat's home, or where a new chat goes. */
const home = $derived(
  views.homes.find((h) => (chat ? h.id === chat.home : h.selected)),
);
/** A turn runs that Stop can stop. */
const stoppable = $derived(!demoBuild && !!chat && canStop(chat, home));
const touch = window.matchMedia("(pointer: coarse)");

/**
 * The bot the box writes to, where the client shows bots: the chat's, or the
 * one a new chat starts.
 */
const bot = $derived.by(() => {
  if (!views.bots) return null;
  if (chat) return chat.bot && chat.title;
  return newBot.bot?.name ?? null;
});

const privacy = $derived(accountControls(views));

/** A new chat's model, once picked. */
let picked = $state<string | null>(null);
const newChatModel = $derived(picked ?? unlockedDefault(privacy));
/** A new chat's reasoning effort, once picked: null for the default. */
let pickedEffort = $state<string | null>();

/**
 * What a new chat starts with: the model picked, and the effort that the
 * effort's menu shows, which is none for "Default" and while it names none;
 * and whether the menu names its effort, for none to be the model's default
 * then. A task and the connect line start the same chat as the composer.
 */
export function picks() {
  return {
    model: chat ? null : newChatModel,
    effort: shownEffort ?? undefined,
    names_effort: effortWaits !== "unnamed",
  };
}

/**
 * The model the chat runs on, or a new chat's: the one picked, else the one
 * the client has new chats run on.
 */
const model = $derived(
  chat ? chat.model : (newChatModel ?? views.settings?.new_chat_model ?? null),
);

// The log keeps the last choice across visits. Only show problems with
// a choice made here, but hold Send for any pending choice.
let requestedModel = $state<string | null>(null);
const choice = $derived(chat?.model_selection);
const answer = $derived(
  choice?.model === requestedModel ? choice.outcome : null,
);
const pendingModel = $derived(
  choice?.outcome.kind === "pending" ? choice.model : null,
);
const switching = $derived(pendingModel !== null);
const locked = $derived(teeRequired(home, views.settings?.privacy));
const hold = $derived(
  sendHold(
    home,
    views.settings,
    views.models,
    chat ? chat.recorded_model : newChatModel,
  ),
);
const chooseTee = $derived(hold === "model" || hold === "unknown");
const canSend = $derived(!hold && !switching && draft.sendable);

/** Other ways to send on this page follow the same lock. */
export function sendHeld() {
  return hold !== null || (chat?.model_choices !== undefined && switching);
}

const listed = $derived(views.models.find((m) => m.id === model));
/** Whether `model` sees images. One that isn't listed doesn't. */
const seesImages = $derived(listed?.sees_images ?? false);
/** The efforts to pick from: `model`'s, on a home that sets them. */
const efforts = $derived(home?.lacks_effort ? [] : (listed?.efforts ?? []));
/**
 * What the effort's menu waits on, when it can't be opened: the account's
 * settings, until they are read, when it names no effort; then a pick on its
 * way, which it names: a new chat's to the settings, as any change of them
 * is, and an open chat's to its home.
 */
const effortWaits = $derived.by(() => {
  const settings = views.settings;
  if (!settings || settings.loading) return "unnamed";
  return (chat ? chat.asked_effort : settings.pending) ? "named" : null;
});
/**
 * The chat's effort, or the one it asked its home for; or a new chat's: the
 * one picked, else the settings'.
 */
const effort = $derived.by(() => {
  if (chat?.asked_effort) return chat.asked_effort.effort;
  if (chat) return chat.effort ?? null;
  if (pickedEffort !== undefined) return pickedEffort;
  return views.settings?.effort ?? null;
});
/** The effort the menu shows: `effort`, if it is named and `model` takes it. */
const shownEffort = $derived(
  effortWaits !== "unnamed" && effort !== null && efforts.includes(effort)
    ? effort
    : null,
);

// The picks and refusals are the chat's they were made for.
$effect(() => {
  void id;
  picked = null;
  requestedModel = null;
  pickedEffort = undefined;
  refused = [];
});

// A later chat revision can turn a completed choice into "changed".
$effect(() => {
  if (choice?.outcome.kind === "done") requestedModel = null;
});

function chooseModel(intent: ChooseModel) {
  requestedModel = intent.model;
  dispatch(intent);
}

/**
 * A Free pick belongs to this chat alone. Keep the stored choice for
 * when a plan starts, even when it tracks the last model picked.
 */
function pick(next: string) {
  const target = views.models.find((m) => m.id === next);
  if (locked && target?.level !== "tee") return;
  if (chat) {
    if (switching) return;
    const seen = chat.model_selection_seen;
    if (seen != null && target?.level === "tee") {
      requestedModel = next;
      return dispatch({
        kind: "select_model",
        chat: chat.id,
        model: next,
        seen,
      });
    }
    requestedModel = null;
    return dispatch({ kind: "set_model", chat: chat.id, model: next });
  }
  picked = next;
  if (onFree(views.models, views.credits)) return;
  const prefs = privacy?.preferences;
  if (prefs && !prefs.in_force.tee_only) {
    // The next new chat keeps the queued default.
    if (prefs.last_edit?.outcome.kind === "pending") return;
    const saved = prefs.asked.unlocked_model;
    if (saved.kind === "fixed" || (saved.kind === "last_used" && saved.model === next)) {
      return;
    }
    return dispatch({
      kind: "set_privacy",
      seen: prefs.seen,
      change: {
        kind: "unlocked_model",
        value: { kind: "last_used", model: next },
      },
    });
  }
  const settings = views.settings;
  if (!settings || settings.model_fixed || settings.model === next) return;
  setSettings(settings, { model: next });
}

/**
 * Sets the open chat's reasoning effort, null for the model's default. With
 * none open, sets the new chat's, which the core writes as the settings' for
 * new chats too unless they fix theirs.
 */
function pickEffort(next: string | null) {
  if (chat) {
    return dispatch({ kind: "set_effort", chat: chat.id, effort: next });
  }
  pickedEffort = next;
  dispatch({ kind: "set_new_chat_effort", effort: next });
}

/** Attaches `files`, saying why for each one refused. */
export async function attach(files: File[]) {
  if (demoBuild) {
    if (files.length) showDemoReply();
    return;
  }
  refused = await draft.attach(files);
}

function send() {
  if (!canSend) return;
  if (demoBuild) {
    showDemoReply();
  } else {
    const text = draft.text.trim();
    const attachments = draft.attachments;
    sendMessage({ chat: id, text, ...picks(), attachments }, opening);
  }
  draft.clear();
  requestedModel = null;
  refused = [];
  if (!demoBuild) onsend?.();
  // Send's button, if it was clicked, is disabled or gone: back to the box,
  // but for a touch screen, whose keyboard that would open.
  if (!touch.matches) textarea.focus();
}

function onkeydown(e: KeyboardEvent) {
  if (composerKey(e, { touch: touch.matches }) === "send") {
    e.preventDefault();
    send();
  }
}

function oninput() {
  if (!demoBuild) dispatch({ kind: "typing", chat: id });
}

function onfocus() {
  if (!demoBuild) dispatch({ kind: "focus", chat: id });
}

function onpointerdown() {
  if (!demoBuild) dispatch({ kind: "tap", chat: id });
}

function onpaste(e: ClipboardEvent) {
  const data = e.clipboardData;
  if (!data) return;
  // Text pastes as text, even beside a picture of it, as Office copies it.
  const text = data.types.includes("text/plain");
  if (demoBuild && text) return;
  const files = text ? pastedText(data.getData("text/plain")) : [...data.files];
  if (!files.length) return;
  e.preventDefault();
  attach(files);
}

/** A paste of `text` as a file, if it would take the text past the cap. */
function pastedText(text: string): File[] {
  if (!pastesPastCap(textarea, text)) return [];
  const name = pastedName(draft.files.map((file) => file.name));
  return [new File([text], name, { type: "text/plain" })];
}

function onpick(e: Event & { currentTarget: HTMLInputElement }) {
  const input = e.currentTarget;
  attach([...(input.files ?? [])]);
  // So that picking the same file again still counts.
  input.value = "";
}

// A rewind puts its message back here, once, and a refused send its
// message, never over what the user has written or attached since.
$effect(() => {
  const fill = views.composer;
  if (demoBuild || !fill || fill.chat !== id) return;
  views.composer = null;
  if (fill.unsent && !untrack(() => draft.empty)) return;
  draft.fill(fill.text, fill.attachments);
  textarea.focus();
});

// The border box keeps its width when the scrollbar appears.
let width = $state(0);
let tallest: { draft: typeof draft; length: number; width: number } | null = null;

// Grow with the text, up to the CSS max-height. There, a longer text only
// scrolls, so it isn't measured, which would lay all of it out again.
$effect(() => {
  const length = draft.text.length;
  if (
    width === tallest?.width &&
    tallest.draft === draft &&
    length >= tallest.length
  ) {
    return;
  }
  textarea.style.height = "auto";
  const height = textarea.scrollHeight;
  textarea.style.height = `${height}px`;
  tallest = height > textarea.clientHeight ? { draft, length, width } : null;
});
</script>

<form
  class="composer"
  onsubmit={(e) => {
    e.preventDefault();
    send();
  }}
>
  {#snippet chip(file: ComposerFile)}
    <FileChip
      name={file.name}
      size={file.size}
      busy={file.state.kind === "uploading" ? "Uploading" : null}
      why={file.state.kind === "failed" ? file.state.why : null}
      onretry={file.state.kind === "failed" && file.file
        ? () => draft.retry(file.id)
        : undefined}
      onremove={() => draft.remove(file.id)}
    />
  {/snippet}
  <!-- A plain tile until its thumbnail is made. -->
  {#snippet tile(file: ComposerFile, made: Blob | null)}
    <div class="tile" title={file.name}>
      {#if made}
        <!-- One the browser can't draw is a chip. -->
        <img
          alt={file.name}
          onload={(e) => {
            if (file.thumbnail) measured(file.thumbnail, e.currentTarget);
          }}
          onerror={() => (file.thumbnail = Promise.resolve(null))}
          {@attach drawn(made)}
        />
      {:else}
        <span class="sr-only">{file.name}</span>
      {/if}
      {#if file.state.kind === "uploading"}
        <span class="busy"><Spinner size={14} /></span>
        <span class="sr-only">Uploading</span>
      {/if}
      <button
        type="button"
        class="remove"
        aria-label="Remove {file.name}"
        title="Remove"
        onclick={() => draft.remove(file.id)}
      >
        <Icon name="x" size={12} stroke={2.5} />
      </button>
    </div>
  {/snippet}
  {#if draft.files.length}
    <ul class="files" aria-label="Attached files">
      {#each draft.files as file (file.id)}
        <li>
          <!-- A picture that failed to upload is a chip, which says why. -->
          {#if file.thumbnail && file.state.kind !== "failed"}
            {#await file.thumbnail}
              {@render tile(file, null)}
            {:then made}
              {#if made}{@render tile(file, made)}{:else}{@render chip(file)}{/if}
            {/await}
          {:else}
            {@render chip(file)}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if !seesImages && draft.files.some(isImage)}
    <p class="note">
      This model can't see images, so it gets the file but not the picture.
    </p>
  {/if}
  {#each refused as why}
    <p class="error-text" role="alert">{why}</p>
  {/each}
  <label for="composer-text" class="sr-only">Message</label>
  <textarea
    id="composer-text"
    bind:this={textarea}
    bind:offsetWidth={width}
    bind:value={draft.text}
    rows="1"
    placeholder={placeholder(!!chat, bot)}
    {onkeydown}
    {oninput}
    {onfocus}
    {onpointerdown}
    {onpaste}
  ></textarea>
  {#if switching}
    <p class="note" role="status">Switching model…</p>
  {:else if answer?.kind === "refused"}
    <p class="error-text" role="alert">{answer.message}</p>
  {:else if answer?.kind === "changed"}
    <p class="note" role="status">
      The chat changed since you chose a model. Choose again.
    </p>
  {/if}
  {#if hold && !switching}
    <p class="note" role="status">
      {#if hold === "route"}
        {home?.name} sends messages outside a TEE. Start a new chat on a home
        that uses a TEE.
      {:else if hold === "waiting"}
        Waiting for {home?.name} to report how it connects to models.
      {:else if hold === "unknown"}
        We can’t tell if this model runs in a TEE.
      {:else}
        This model runs outside a TEE. TEE models only is on.
      {/if}
      {#if privacy && hold !== "waiting"}
        <a
          href={settingsPath("agent")}
          onclick={(e) => openSettings(e, "agent", { id: LOCK_SWITCH })}
        >Turn off TEE models only</a>
      {/if}
    </p>
  {/if}
  <div class="bar">
    <div class="tools">
      {#if !demoBuild}
        <button
          type="button"
          class="ghost icon attach"
          aria-label="Attach files"
          title="Attach files"
          onclick={() => picker?.click()}
        >
          <Icon name="paperclip" size={18} />
        </button>
        <input bind:this={picker} type="file" multiple hidden onchange={onpick} />
        {@const prompt =
          chooseTee && !switching ? "Choose a TEE model" : undefined}
        {#if chat?.model_choices}
          <ChatPrivacy
            chat={chat.id}
            options={chat.model_choices}
            models={views.models}
            value={pendingModel ?? model}
            {prompt}
            {switching}
            restrictions={views.settings?.privacy?.in_force}
            onchoose={chooseModel}
          />
        {:else}
          <ModelPicker
            models={locked
              ? views.models.filter((m) => m.level === "tee")
              : views.models}
            {prompt}
            credits={views.credits}
            value={pendingModel ?? model}
            {switching}
            label="Model"
            home={home ?? null}
            chatLevel={chat?.level ?? null}
            onpick={pick}
          />
        {/if}
        <EffortPicker
          {efforts}
          value={effort}
          waits={effortWaits}
          onpick={pickEffort}
        />
      {/if}
    </div>
    {#if stoppable && draft.empty && chat}
      <StopButton {chat} />
    {:else}
      <button
        type="submit"
        class="icon send"
        aria-label="Send"
        title="Send"
        disabled={!canSend}
      >
        <Icon name="send" size={18} stroke={2.25} />
      </button>
    {/if}
  </div>
</form>

<style>
  .composer {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-3) var(--space-3) var(--space-2) var(--space-4);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-xl);
    background: var(--surface);
    box-shadow: var(--shadow-md);
  }

  .composer:focus-within {
    border-color: color-mix(in srgb, var(--focus) 60%, transparent);
  }

  textarea {
    display: block;
    min-height: 1.6rem;
    max-height: 14rem;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-strong);
    line-height: var(--lh-body);
    resize: none;
  }

  textarea:focus-visible {
    outline: none;
  }

  textarea::placeholder {
    color: var(--text-muted);
  }

  .files {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0 0 var(--space-1);
    padding: 0;
    list-style: none;
  }

  .tile {
    position: relative;
    width: 56px;
    height: 56px;
    overflow: hidden;
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .tile img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .busy {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgb(0 0 0 / 0.35);
    color: #fff;
  }

  .remove {
    position: absolute;
    top: 3px;
    right: 3px;
    width: 1.25rem;
    height: 1.25rem;
    padding: 0;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.6);
    color: #fff;
  }

  .remove:hover {
    background: rgb(0 0 0 / 0.8);
  }

  .note {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .bar {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    justify-content: space-between;
  }

  .tools {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    min-width: 0;
    margin-left: calc(-1 * var(--space-2));
  }

  /* Closer to the paperclip, as its padding stands in for their gap. */
  .attach ~ :global(.picker) {
    margin-left: calc(-1 * var(--space-2));
  }

  /* The effort stays whole where the model's name is cut short. */
  .attach ~ :global(.picker ~ .picker) {
    flex: none;
    margin-left: 0;
  }

  .attach {
    flex: none;
    color: var(--text-muted);
  }

  .send {
    flex: none;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: 50%;
  }

  @media (max-width: 639px) {
    textarea {
      max-height: calc(6lh);
    }
  }
</style>
