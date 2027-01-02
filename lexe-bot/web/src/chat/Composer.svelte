<script lang="ts">
import {
  history,
  historyKeymap,
  insertNewline,
  standardKeymap,
} from "@codemirror/commands";
import {
  Compartment,
  EditorSelection,
  EditorState,
  type Extension,
  Prec,
} from "@codemirror/state";
import {
  EditorView,
  placeholder as emptyText,
  keymap,
} from "@codemirror/view";
import { tick, untrack } from "svelte";
import type { ChatView, DrawnOpening } from "../../wasm/lexe_bot_wasm.js";
import { newBot, sendMessage } from "../bots/newBot.svelte";
import { demoBuild } from "../lib/demo";
import { device } from "../lib/device.svelte";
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
import SwitchWarning from "../privacy/SwitchWarning.svelte";
import { openSettings, settingsDestination } from "../settings/open";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { drawn, measured } from "./attached";
import {
  composerKey,
  pastedName,
  pastesPastCap,
  placeholder,
  TOO_LONG,
} from "./composer";
import { breakContainedLine, markerKeymap } from "./containerKeys";
import {
  type ComposerFile,
  type Draft,
  draftOf,
  isImage,
} from "./drafts.svelte";
import EffortPicker from "./EffortPicker.svelte";
import FileChip from "./FileChip.svelte";
import { IMAGE_TYPES, IncognitoDraft } from "./incognitoDraft.svelte";
import { liveStyling } from "./liveStyling";
import ModelPicker from "./ModelPicker.svelte";
import { messageLanguage } from "./messageLanguage";
import { canStop } from "./run";
import StopButton from "./StopButton.svelte";

/**
 * The message box under a chat. It grows with its text; Enter sends or breaks
 * the line, as `composerKey` says; while a turn runs and the box is empty,
 * Stop takes Send's place. It tells the core of focus, each keystroke and each
 * click in the box, for the core to wake the chat's home and warm its model.
 * The box is a CodeMirror editor that behaves as a text area: see
 * `editorState`. Its text is Markdown, whose bold, italics, quotes and lists
 * show as typed: see `./liveStyling`.
 *
 * Files come in by its button, by a paste of files or of text that would take
 * the message past the core's cap, and by a drop on the chat (`attach`). Each
 * is a chip above the box, or a picture a tile, while it uploads and once it
 * has, and Send waits for them all. The chat's text and files are kept until
 * sent. An incognito chat's are the client's alone to keep, and it takes only
 * images. Its Send waits for the turn that runs, and first asks about a model
 * outside a TEE.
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

/** The box's editor, while it shows. */
let editor: EditorView | undefined;
let picker = $state<HTMLInputElement>();
/** Why each file of the last attach, or the last paste, was refused. */
let refused = $state<string[]>([]);

const id = $derived(chat?.id ?? null);
const incognito = $derived(!!chat?.incognito);
/** An incognito chat's draft, which the client holds. */
const unsaved = $derived.by(() => {
  const view = incognito && untrack(() => chat?.incognito);
  return id && view ? new IncognitoDraft(id, view) : null;
});
const saved = $derived(draftOf(id));
const draft = $derived(unsaved ?? saved);
$effect.pre(() => {
  const view = chat?.incognito;
  if (view) untrack(() => unsaved?.follow(view));
});
/** The chat's home, or where a new chat goes. */
const home = $derived(
  views.homes.find((h) => (chat ? h.id === chat.home : h.selected)),
);
const attachWords = $derived(unsaved ? "Attach images" : "Attach files");
/** What a screen reader hears of a file on its way. */
const adding = $derived(unsaved ? "Adding" : "Uploading");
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
/** An incognito chat takes its next message only once its turn has ended. */
const turnRuns = $derived(incognito && chat?.run !== "idle");
const canSend = $derived(
  !hold && !switching && !turnRuns && draft.sendable,
);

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

/** Focuses the box, but for a touch screen, whose keyboard that would open. */
function focusBox() {
  if (!touch.matches) editor?.focus();
}

/**
 * Focuses the box after a pick, for the user to type at once. The pick's
 * menu gives the focus back to its button as it closes, so this comes after.
 */
function focusAfterPick() {
  tick().then(focusBox);
}

function chooseModel(intent: ChooseModel) {
  requestedModel = intent.model;
  dispatch(intent);
  // A choice confirmed in a dialog leaves the focus where the dialog does.
  if (intent.warning === "none") focusAfterPick();
}

/**
 * A Free pick belongs to this chat alone. Keep the stored choice for
 * when a plan starts, even when it tracks the last model picked.
 */
function pick(next: string) {
  const target = views.models.find((m) => m.id === next);
  if (switching || (locked && target?.level !== "tee")) return;
  focusAfterPick();
  if (chat) {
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
  focusAfterPick();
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
  const to = draft;
  const why = await to.attach(files);
  if (draft === to) refused = why;
}

/** An incognito message that waits for the person to confirm its model. */
let asking = $state.raw<{ answer: string | null } | null>(null);
const confirms = $derived(chat?.incognito?.confirm ?? null);
/** The client no longer asks, as another model was picked or the chat went. */
$effect(() => {
  if (!confirms) asking = null;
});

/**
 * Sends the incognito chat's draft, or `answer` in its place, which a card
 * offers: once the person confirms a model outside a TEE, where the client
 * asks for that.
 */
function sendIncognito(answer: string | null) {
  if (confirms) asking = { answer };
  else sendUnsaved(answer);
}

function confirmSend(answer: string | null) {
  if (chat && confirms) {
    const { model, seen } = confirms;
    dispatch({
      kind: "choose_model",
      chat: chat.id,
      model,
      seen,
      warning: "confirmed",
    });
  }
  asking = null;
  sendUnsaved(answer);
}

/** The client empties the draft as it sends it, and keeps one it refuses. */
function sendUnsaved(answer: string | null) {
  if (!id || !unsaved) return;
  const typed = unsaved.text;
  if (answer !== null) unsaved.text = answer;
  dispatch({ kind: "send_incognito", chat: id });
  if (answer !== null) unsaved.text = typed;
  requestedModel = null;
  refused = [];
  onsend?.();
  focusBox();
}

/**
 * Sends a card's `answer` in an incognito chat, beside what the box holds.
 * The images attached would go with it, so `answerable` says when it can't.
 */
export function sendAnswer(answer: string) {
  if (answerable()) sendIncognito(answer);
}

export function answerable() {
  return !hold && !turnRuns && !draft.files.length;
}

function send() {
  if (!canSend) return;
  if (unsaved) return sendIncognito(null);
  if (demoBuild) {
    showDemoReply();
  } else {
    const text = draft.text.trim();
    const attachments = saved.attachments;
    sendMessage({ chat: id, text, ...picks(), attachments }, opening);
  }
  saved.clear();
  requestedModel = null;
  refused = [];
  if (!demoBuild) onsend?.();
  // Send's button, if it was clicked, is disabled or gone: back to the box.
  focusBox();
}

/**
 * Sends on Enter, or breaks the line, which continues a quote or a list or ends
 * it: see `composerKey` and `breakContainedLine`. An Enter held since it made a
 * pick repeats in the box, and doesn't send.
 */
function onkey(view: EditorView, e: KeyboardEvent): boolean {
  const key = composerKey(e, {
    sendWith: device.sendWith,
    touch: touch.matches,
  });
  if (key === "send" && !e.repeat) send();
  else if (key === "newline") breakContainedLine(view) || insertNewline(view);
  return key !== null;
}

/** Attaches a paste of files, or of text past the cap, in its place. */
function onpaste(e: ClipboardEvent, view: EditorView): boolean {
  const data = e.clipboardData;
  if (!data) return false;
  // Text pastes as text, even beside a picture of it, as Office copies it.
  const text = data.types.includes("text/plain");
  if (demoBuild && text) return false;
  const files = text
    ? pastedText(view, data.getData("text/plain"))
    : [...data.files];
  if (!files.length) return false;
  // An incognito chat takes no text files.
  if (text && unsaved) refused = [TOO_LONG];
  else attach(files);
  return true;
}

/** A paste of `text` as a file, if it would take the text past the cap. */
function pastedText(view: EditorView, text: string): File[] {
  const { doc, selection } = view.state;
  const { from, to } = selection.main;
  if (!pastesPastCap(doc.length, to - from, text)) return [];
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
  saved.fill(fill.text, fill.attachments);
  editor?.focus();
});

/** An incognito chat is open from before its first message. */
const begun = $derived(!!chat && !(incognito && !views.blocks.items.length));
const emptyWords = $derived(placeholder(begun, bot));
/** The words the box shows while empty, which change with the chat. */
const emptyWordsSlot = new Compartment();
/** The draft the editor shows, and its text as the editor last saw it. */
let shown: { draft: Draft | IncognitoDraft; text: string } | null = null;

/**
 * The box shows `words` while empty, drawn by CSS: screen readers take the
 * editor's text for the box's, so it holds none of them, as a text area's
 * placeholder wouldn't.
 */
function showsWhileEmpty(words: string): Extension {
  const drawn = document.createElement("span");
  drawn.dataset.words = words;
  return [
    emptyText(drawn),
    EditorView.contentAttributes.of({ "aria-placeholder": words }),
  ];
}

/**
 * The editor's state for `text`, the cursor at its end. It behaves as the
 * text area it replaced: wrapped, with the user's own edits to undo and none
 * from before, the cursor scrolled just into view, and a copy or cut of
 * nothing copying nothing, where an editor's would take the line. Its text
 * is CommonMark, of which it draws only bold, italics, quotes and lists.
 */
function editorState(text: string): EditorState {
  return EditorState.create({
    doc: text,
    selection: EditorSelection.cursor(text.length),
    extensions: [
      Prec.highest(keymap.of([{ any: onkey }])),
      keymap.of([
        ...historyKeymap,
        ...markerKeymap(
          standardKeymap.filter((binding) => binding.key !== "Enter"),
        ),
      ]),
      history(),
      messageLanguage,
      liveStyling,
      emptyWordsSlot.of(showsWhileEmpty(untrack(() => emptyWords))),
      // A text area's: wrapped, with its tab stops, the cursor scrolled just
      // into view where the editor would keep it a few pixels from the edge,
      // and checked and corrected, sentences capitalized, with the browser's
      // writing suggestions.
      EditorView.lineWrapping,
      EditorState.tabSize.of(8),
      EditorView.cursorScrollMargin.of(0),
      EditorView.contentAttributes.of({
        id: "composer-text",
        "aria-labelledby": "composer-label",
        autocapitalize: "sentences",
        autocorrect: "on",
        spellcheck: "true",
        writingsuggestions: "true",
      }),
      EditorView.domEventHandlers({
        paste: onpaste,
        copy: (_, view) => view.state.selection.main.empty,
        cut: (_, view) => view.state.selection.main.empty,
        // Files dropped go to the chat, which attaches them, not into the
        // text, as the editor would put them.
        drop: (e) => !!e.dataTransfer?.types.includes("Files"),
      }),
      EditorView.domEventObservers({
        focus: () => {
          if (!demoBuild) dispatch({ kind: "focus", chat: id });
        },
        pointerdown: () => {
          if (!demoBuild) dispatch({ kind: "tap", chat: id });
        },
      }),
      // The draft takes each edit, and the core hears of it. A change from
      // outside starts the editor afresh instead: see below.
      EditorView.updateListener.of((update) => {
        if (!update.docChanged || !shown) return;
        shown.text = update.state.doc.toString();
        shown.draft.text = shown.text;
        if (!demoBuild) dispatch({ kind: "typing", chat: id });
      }),
    ],
  });
}

/** Shows the editor in `box`, on the draft's text. */
function showEditor(box: HTMLElement) {
  const text = untrack(() => draft.text);
  shown = { draft: untrack(() => draft), text };
  const view = new EditorView({ parent: box, state: editorState(text) });
  editor = view;
  return () => {
    view.destroy();
    editor = undefined;
  };
}

// Another chat's draft, or a change to the draft from outside the box, as a
// send or a rewind makes, starts the editor afresh on its text.
$effect(() => {
  const text = draft.text;
  if (!editor || (shown?.draft === draft && shown.text === text)) return;
  shown = { draft, text };
  editor.setState(editorState(text));
});

$effect(() => {
  const words = emptyWords;
  editor?.dispatch({
    effects: emptyWordsSlot.reconfigure(showsWhileEmpty(words)),
  });
});
</script>

{#if asking && confirms}
  {@const { answer } = asking}
  <SwitchWarning
    title="Send to {views.models.find((m) => m.id === confirms.model)?.name ??
      confirms.model}?"
    level={confirms.level}
    restrictions={views.settings?.privacy?.in_force}
    action="Send"
    onconfirm={() => confirmSend(answer)}
    oncancel={() => (asking = null)}
  />
{/if}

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
      busy={file.state.kind === "uploading" ? adding : null}
      why={file.state.kind === "failed" ? file.state.why : null}
      onretry={file.state.kind === "failed" && file.file
        ? () => saved.retry(file.id)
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
        <span class="sr-only">{adding}</span>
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
      This model can't see images{unsaved
        ? "."
        : ", so it gets the file but not the picture."}
    </p>
  {/if}
  {#each refused as why}
    <p class="error-text" role="alert">{why}</p>
  {/each}
  <!-- The editor's name. A label names only a form control by itself, so
  the editor points to it. -->
  <!-- svelte-ignore a11y_label_has_associated_control -->
  <!-- biome-ignore lint/a11y/noLabelWithoutControl: as above. -->
  <label id="composer-label" class="sr-only">Message</label>
  <div class="box" {@attach showEditor}></div>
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
          href={settingsDestination("agent", LOCK_SWITCH)}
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
          aria-label={attachWords}
          title={attachWords}
          onclick={() => picker?.click()}
        >
          <Icon name="paperclip" size={18} />
        </button>
        <input
          bind:this={picker}
          type="file"
          multiple
          hidden
          accept={unsaved ? IMAGE_TYPES : undefined}
          onchange={onpick}
        />
        {@const prompt =
          chooseTee && !switching ? "Choose a TEE model" : undefined}
        {#if chat && (unsaved || chat.model_choices)}
          <ChatPrivacy
            chat={chat.id}
            options={chat.model_choices ?? []}
            models={views.models}
            value={pendingModel ?? model}
            {prompt}
            {switching}
            restrictions={views.settings?.privacy?.in_force}
            suppresses={!unsaved}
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
    {#if chat && stoppable && (draft.empty || turnRuns)}
      <StopButton {chat} />
    {/if}
    <!-- Beside Stop, so that a press of it just as the turn ends can't send. -->
    {#if !stoppable || !draft.empty}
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

  /* The editor, drawn as the text area it replaced: the page's font, no
   * padding, wrapped as a text area wraps, growing with its text up to a
   * height, then scrolling within the text area's rounded corners, but for
   * the left ones, which would clip a quote's bar. Where a browser can, it
   * rounds the text's height to whole pixels, as the text area's height
   * was. */
  .box :global(.cm-editor) {
    min-height: 1.6rem;
    height: calc-size(auto, round(size, 1px));
    max-height: 14rem;
    color: var(--text-strong);
    line-height: var(--lh-body);
  }

  .box :global(.cm-editor.cm-focused) {
    outline: none;
  }

  .box :global(.cm-scroller) {
    overflow-y: auto;
    border-radius: 0 var(--radius) var(--radius) 0;
    font-family: inherit;
    line-height: inherit;
  }

  .box :global(.cm-content) {
    padding: 0;
    caret-color: var(--text-strong);
    white-space: pre-wrap;
    word-break: normal;
    overflow-wrap: break-word;
  }

  .box :global(.cm-line) {
    padding: 0;
  }

  .box :global(.cm-placeholder) {
    color: var(--text-muted);
  }

  .box :global(.cm-placeholder [data-words]::before) {
    content: attr(data-words);
  }

  /* The editor puts images with no width beside each hidden mark. Out of the
   * text's flow, they let no line break there, as between a bold word and its
   * full stop. */
  .box :global(.cm-widgetBuffer) {
    position: absolute;
  }

  /* The marks of a styled span, where they show. */
  .box :global(.cm-md-mark) {
    color: var(--text-muted);
  }

  /* A line in quotes and lists, as a reply's are drawn: each moves its text
   * in, by a step that matches `blockquote` and the lists in `app.css`, and a
   * quote has a bar. With nothing but hidden markers
   * in it, it is still a line tall. */
  .box :global(.cm-md-contained) {
    --bar: 3px;
    --quote: calc(var(--bar) + var(--space-4));
    --quote-bar: linear-gradient(var(--border-strong) 0 0);
    --item: var(--space-6);
    position: relative;
    min-height: 1lh;
    padding-left: var(--indent);
    background: var(--bars);
  }

  .box :global(.cm-md-quote) {
    color: var(--text-2);
  }

  /* The marker of an item that a quote is in, not the other way round. */
  .box :global(.cm-md-unquoted) {
    color: var(--text-strong);
  }

  /* An item's bullet, which the browser draws as a list's, beside where the
   * item's text starts. */
  .box :global(.cm-md-bullet) {
    display: list-item;
    position: absolute;
    top: 0;
    left: var(--indent);
    list-style: disc outside;
  }

  .box :global(.cm-md-nested) {
    list-style-type: circle;
  }

  /* An ordered item's number, set against its text, from `--start` to `--end`
   * of a line whose text starts at `--indent`. */
  .box :global(.cm-md-number) {
    display: inline-block;
    width: calc(var(--end) - var(--start));
    margin-left: calc(var(--start) - var(--indent));
    margin-right: calc(var(--indent) - var(--end));
    font-variant-numeric: tabular-nums;
    text-align: right;
    text-indent: 0;
    white-space: pre;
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
  }

  .tools {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    min-width: 0;
    margin-right: auto;
    margin-left: calc(-1 * var(--space-2));
  }

  /* Closer to the paperclip, as its padding stands in for their gap. */
  .attach ~ :global(.picker) {
    flex-shrink: 1e6;
    margin-left: calc(-1 * var(--space-2));
  }

  /* The effort stays whole until the model's name is cut to nothing, as with
   * the text enlarged on a small phone: then it is cut too, clear of Send. */
  .attach ~ :global(.picker ~ .picker) {
    flex-shrink: 1;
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
    .box :global(.cm-editor) {
      max-height: calc(6lh);
    }
  }

  /* Over a small phone's keyboard, Send stays in view under a long text. */
  @media (max-height: 25rem) {
    .box :global(.cm-editor) {
      max-height: calc(3lh);
    }
  }
</style>
