<script lang="ts">
import { tick } from "svelte";
import type {
  ChatSummary,
  Intent,
  RoutineChatView,
  RoutineView,
  ScheduleView,
} from "../../wasm/lexe_bot_wasm.js";
import { zoneView } from "../lib/client";
import { day, dayAndTime, LOCAL_TZ } from "../lib/format";
import { chatPath, followLink } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";
import { city } from "../settings/about";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import {
  describeSchedule,
  makeSchedule,
  NEW_FIELDS,
  type Repeat,
  type ScheduleFields,
  scheduleFields,
  scheduleLine,
  WEEKDAYS,
  weekOrder,
} from "./schedule";
import {
  asksFirst,
  freeWaitLine,
  routineState,
  stateLine,
  switchLabel,
} from "./state";

/**
 * Routines: prompts a home runs on a schedule, with nobody present. Each can
 * be turned on or off, run now, edited or deleted; a new one is a prompt, a
 * schedule and maybe a name, in the form that edits one too. A bot's
 * routines run on its home and post in its chat, so their form asks for
 * neither.
 */
let {
  routines,
  label = "Your routines",
  bot = null,
  adds = true,
}: {
  routines: RoutineView[];
  /** The list's name, for a screen reader. */
  label?: string;
  /** The bot whose routines these are. */
  bot?: ChatSummary | null;
  /** Whether it offers a new routine. */
  adds?: boolean;
} = $props();

const id = $props.id();
/** The most characters of a name, as the core's `Routine::MAX_NAME_CHARS`. */
const MAX_NAME = 60;
let prompt = $state("");
let name = $state("");
/** The form's choice of when, or, editing, to keep a schedule it can't show. */
let repeat = $state<Repeat | "kept">(NEW_FIELDS.repeat);
let date = $state(NEW_FIELDS.date);
let time = $state(NEW_FIELDS.time);
/** A weekly routine's days, each replaced, never changed in place. */
let days = $state.raw(NEW_FIELDS.days);
let expr = $state(NEW_FIELDS.expr);
let home = $state("");
let chat = $state("");
let auto = $state(false);
let checked = $state(false);
/**
 * The routine the form edits, and its schedule's fields as the form showed
 * them, null if it couldn't. The edit button to give focus back to after.
 */
let editing = $state.raw<{
  routine: RoutineView;
  shown: ScheduleFields | null;
  button: HTMLElement;
} | null>(null);
let promptField = $state<HTMLTextAreaElement>();
/** A new routine's form is open, from "New routine" until added or left. */
let adding = $state(false);
let newButton = $state<HTMLButtonElement>();
/** "New routine" takes the focus once it shows, after a new routine's form. */
let focusNew = false;
/**
 * The form shows to edit or add a routine, or, outside a bot, while there
 * are none.
 */
const formShown = $derived(
  !!editing || adding || (adds && !bot && !routines.length),
);
/** The days a weekly routine may pick, in this browser's order. */
const week = weekOrder();

/**
 * The schedule to save. While an edit leaves the form's schedule fields as
 * they were loaded, it keeps the routine's own schedule, so that a cron the
 * form would write another way, such as `0 10 * * 4,1`, or a one-off's exact
 * time, survives. One the form can't show is kept as its own choice, but the
 * core can't save one of a kind this app doesn't know, so that one needs a
 * new schedule.
 */
const schedule = $derived.by(() => {
  const own = editing?.routine.schedule ?? null;
  if (repeat === "kept") return own?.kind === "unknown" ? null : own;
  const made = makeSchedule({ repeat, date, time, days, expr });
  const loaded = editing?.shown && makeSchedule(editing.shown);
  const untouched = loaded && JSON.stringify(loaded) === JSON.stringify(made);
  return untouched ? own : made;
});
/** What the form lacks before it can save, in words; null if nothing. */
const lacking = $derived(
  !prompt.trim()
    ? "Say what the agent should do."
    : repeat === "weekly" && !days.length
      ? "Pick at least one day."
      : !schedule
        ? "Say when."
        : null,
);
const homeId = $derived(
  bot?.home ||
    home ||
    (views.homes.find((h) => h.selected) ?? views.homes[0])?.id ||
    "",
);

function homeName(id: string): string {
  return views.homes.find((h) => h.id === id)?.name ?? "its home";
}

/** A first sync lists only the chats made here until it ends. */
const firstSync = $derived(
  views.session?.kind === "ready" && views.session.account.sync.first_sync,
);

/**
 * Whether chat `id` was deleted: the list lacks it, and no first sync runs,
 * in which it may only be unread yet.
 */
function isDeleted(id: string): boolean {
  return !firstSync && !views.chats.some((c) => c.id === id);
}

function chatTitle(id: string | null): string {
  if (!id) return "a new chat each time";
  if (isDeleted(id)) return "a deleted chat";
  const listed = views.chats.find((c) => c.id === id);
  return listed?.title ?? "a chat still loading";
}

/**
 * The chats "Posting to" offers: the routine's home's, by title. Where a
 * title repeats, each adds its last activity's day, and where the day
 * repeats too, the time.
 */
const chatChoices = $derived.by(() => {
  const chats = views.chats.filter((chat) => chat.home === homeId);
  const dated = ({ title, updated_at }: ChatSummary) =>
    `${title} · ${day(updated_at)}`;
  const titles = counts(chats.map(({ title }) => title));
  const days = counts(chats.map(dated));
  return chats.map((chat) => {
    const { id, title, updated_at } = chat;
    if (titles.get(title) === 1) return { id, label: title };
    const label = dated(chat);
    if (days.get(label) === 1) return { id, label };
    return { id, label: `${title} · ${dayAndTime(updated_at)}` };
  });
});

/** The chat chosen, if "Posting to" doesn't offer it: deleted, or loading. */
const unlisted = $derived(
  chat && !chatChoices.some((option) => option.id === chat) ? chat : null,
);
/**
 * The chat chosen was deleted, so a save posts to a new chat each time. In
 * a first sync it may only be unread yet, so it is kept.
 */
const chatDeleted = $derived(unlisted !== null && !firstSync);

/** How often each of `labels` occurs. */
function counts(labels: string[]): Map<string, number> {
  const seen = new Map<string, number>();
  for (const label of labels) {
    seen.set(label, (seen.get(label) ?? 0) + 1);
  }
  return seen;
}

function save(e: SubmitEvent) {
  e.preventDefault();
  checked = true;
  if (lacking || !schedule || !homeId) return;
  const change = {
    schedule,
    prompt: prompt.trim(),
    name: name.trim() || null,
    posts: postsIn(bot ? bot.id : chatDeleted ? null : chat),
    auto,
  };
  if (!editing) {
    dispatch({
      kind: "save_routine",
      id: null,
      home: homeId,
      enabled: true,
      ...change,
    });
    stopAdding();
    return;
  }
  // It may have been turned on or off since the edit began, so save the
  // routine as it is now.
  const routine = views.routines.find((r) => r.id === editing?.routine.id);
  if (routine) saveRoutine(routine, change);
  stopEditing();
}

/** Posting in chat `id`, or with none, in a new chat each time. */
function postsIn(id: string | null): RoutineChatView {
  return id ? { kind: "chat", id } : { kind: "fresh" };
}

/**
 * Saves `routine` with `change`, the rest of it as it is, except that a
 * deleted chat is saved as none, since a save can't name one.
 */
function saveRoutine(
  routine: RoutineView,
  change: Partial<Extract<Intent, { kind: "save_routine" }>>,
) {
  const { id, home, schedule, prompt, name, enabled, auto } = routine;
  const chat = routine.chat && !isDeleted(routine.chat) ? routine.chat : null;
  const posts = postsIn(chat);
  const kept = { id, home, schedule, prompt, name, posts, enabled, auto };
  dispatch({ kind: "save_routine", ...kept, ...change });
}

/** Opens a new routine's form, at its first field. */
async function startAdding() {
  adding = true;
  await tick();
  promptField?.focus();
}

/** Closes a new routine's form, empty, for "New routine" to show. */
function stopAdding() {
  adding = false;
  clear();
  focusNew = true;
}

// "New routine" shows once the form closes, which for a first routine waits
// until it is listed.
$effect(() => {
  if (!newButton || !focusNew) return;
  focusNew = false;
  newButton.focus();
});

/** Loads `routine` into the form, from its edit `button`. */
async function edit(routine: RoutineView, button: HTMLElement) {
  const shown = scheduleFields(routine.schedule);
  adding = false;
  editing = { routine, shown, button };
  prompt = routine.prompt;
  name = routine.name ?? "";
  ({ repeat, date, time, days, expr } = shown ?? {
    ...NEW_FIELDS,
    repeat: "kept",
  });
  home = routine.home;
  chat = routine.chat ?? "";
  auto = routine.auto;
  checked = false;
  await tick();
  promptField?.focus();
}

/** Ends the edit, focus back on the edit button. */
function stopEditing() {
  const button = editing?.button;
  editing = null;
  clear();
  if (button?.isConnected) button.focus();
}

/** Puts every field back as a new routine's form has it. */
function clear() {
  prompt = name = "";
  ({ repeat, date, time, days, expr } = NEW_FIELDS);
  home = chat = "";
  auto = false;
  checked = false;
}

/** Turns `day` on or off for a weekly routine. */
function toggleDay(day: number) {
  days = days.includes(day) ? days.filter((d) => d !== day) : [...days, day];
}

// A routine deleted while the form edits it leaves nothing to edit.
$effect(() => {
  const id = editing?.routine.id;
  if (id && !views.routines.some((r) => r.id === id)) stopEditing();
});

async function remove(routine: RoutineView) {
  const ok = await confirmDialog({
    title: "Delete this routine?",
    body: "The routine stops running, but the chats it posted to stay.",
    confirmLabel: "Delete",
  });
  if (ok) dispatch({ kind: "delete_routine", id: routine.id });
}

function run(routine: RoutineView) {
  dispatch({ kind: "run_routine", id: routine.id });
}
</script>

{#snippet scheduleText(schedule: ScheduleView)}
  {@const text = describeSchedule(schedule)}
  {text.words}{#if text.code !== null}{" "}<code>{text.code}</code>{/if}{text.zone}
{/snippet}

{#if asksFirst(views.settings, routines)}
  <p class="asks">
    Approvals are on "Ask me first", so a routine stops at its first
    action and waits for you, unless you let it go ahead without asking.
  </p>
{/if}

{#if views.credits?.free}
  <p class="asks">{views.credits.free.routines}</p>
{/if}

{#if routines.length}
  <ul class="list" aria-label={label}>
    {#each routines as routine (routine.id)}
      {@const home = views.homes.find((h) => h.id === routine.home)}
      {@const state = routineState(routine, home)}
      {@const line =
        freeWaitLine(routine, state, home, views.credits) ??
        stateLine(state, homeName(routine.home))}
      <li class={["routine", !routine.enabled && "off"]}>
        <div class="text">
          <p class="title">{routine.name || routine.prompt}</p>
          {#if routine.name}<p class="prompt">{routine.prompt}</p>{/if}
          <p class="muted small when">
            {@render scheduleText(routine.schedule)}{#if !bot}{` · on ${homeName(
                routine.home,
              )}, in ${chatTitle(routine.chat)}`}{/if}
            {#if routine.auto}
              <span class="pill">Goes ahead without asking</span>
            {/if}
          </p>
          <p class="muted small">
            {#if state.kind === "pending"}
              <span class="pill warn">{line}</span>
            {:else if state.kind === "waiting"}
              {@const path = chatPath(state.chat)}
              <a href={path} onclick={(e) => followLink(e, path)}>
                {line}
              </a>
            {:else}
              {line}
            {/if}
          </p>
        </div>
        <div class="controls">
          <!-- One that ran once won't run again. -->
          {#if !routine.done}
            <label class="switch">
              <input
                type="checkbox"
                checked={routine.enabled}
                onchange={() =>
                  saveRoutine(routine, { enabled: !routine.enabled })}
              />
              {switchLabel(routine)}
            </label>
          {/if}
          <!-- Disabled while a run waits, so it isn't asked for twice. -->
          <button
            type="button"
            class="ghost icon sm"
            aria-label="Run routine now"
            title="Run now"
            disabled={routine.running}
            onclick={() => run(routine)}
          >
            <Icon name="play" size={16} />
          </button>
          <button
            type="button"
            class="ghost icon sm"
            aria-label="Edit routine"
            title="Edit"
            onclick={(e) => edit(routine, e.currentTarget)}
          >
            <Icon name="pencil" size={16} />
          </button>
          <button
            type="button"
            class="ghost icon sm"
            aria-label="Delete routine"
            title="Delete"
            onclick={() => remove(routine)}
          >
            <Icon name="trash" size={16} />
          </button>
        </div>
      </li>
    {/each}
  </ul>
{:else}
  <p class="none">No routines yet.</p>
{/if}

{#if formShown}
  <form class="new" onsubmit={save} novalidate>
    <h2>{editing ? "Edit routine" : "New routine"}</h2>
    <div class="field">
      <label for="{id}-prompt">Message to the agent</label>
      <textarea
        id="{id}-prompt"
        rows="3"
        placeholder="Summarize what changed in my notes"
        aria-invalid={checked && !prompt.trim()}
        bind:this={promptField}
        bind:value={prompt}
      ></textarea>
    </div>
    <div class="field">
      <label for="{id}-name">Name (optional)</label>
      <input
        id="{id}-name"
        maxlength={MAX_NAME}
        placeholder="Notes summary"
        bind:value={name}
      />
    </div>
    <div class="row">
      <div class="field">
        <label for="{id}-repeat">When</label>
        <select
          id="{id}-repeat"
          value={repeat}
          onchange={(e) => (repeat = e.currentTarget.value as typeof repeat)}
        >
          {#if editing && !editing.shown}
            <option value="kept">
              As it is: {scheduleLine(describeSchedule(editing.routine.schedule))}
            </option>
          {/if}
          <option value="daily">Every day</option>
          <option value="weekdays">Weekdays</option>
          <option value="weekly">Weekly</option>
          <option value="once">Once</option>
          <option value="cron">On a cron schedule</option>
        </select>
      </div>
      {#if repeat === "once"}
        <div class="field">
          <label for="{id}-date">Date</label>
          <input id="{id}-date" type="date" bind:value={date} />
        </div>
      {/if}
      {#if repeat === "cron"}
        <div class="field">
          <label for="{id}-expr">Cron expression</label>
          <input
            id="{id}-expr"
            class="mono"
            placeholder="0 9 * * 1"
            aria-invalid={checked && !schedule}
            bind:value={expr}
          />
        </div>
      {:else if repeat !== "kept"}
        <div class="field">
          <label for="{id}-time">Time</label>
          <input
            id="{id}-time"
            type="time"
            aria-invalid={checked && !schedule}
            bind:value={time}
          />
        </div>
      {/if}
    </div>
    {#if repeat === "weekly"}
      <fieldset class="days">
        <legend>Days</legend>
        {#each week as day (day)}
          <label class="check">
            <input
              type="checkbox"
              aria-label={WEEKDAYS[day]}
              checked={days.includes(day)}
              onchange={() => toggleDay(day)}
            />
            {WEEKDAYS[day].slice(0, 3)}
          </label>
        {/each}
      </fieldset>
    {/if}
    {#if repeat !== "kept"}
      <p class="hint zone">
        Times are in {zoneView(LOCAL_TZ)?.name ?? city(LOCAL_TZ)}.
      </p>
    {/if}
    {#if bot}
      <p class="hint">
        It runs on {homeName(homeId)}, and posts in {bot.title}.
      </p>
    {:else}
      <div class="row">
        <div class="field">
          <label for="{id}-home">On</label>
          <!-- A routine stays on its home, and posts only to its chats. -->
          <select
            id="{id}-home"
            value={homeId}
            disabled={!!editing}
            onchange={(e) => {
              home = e.currentTarget.value;
              chat = "";
            }}
          >
            {#each views.homes as option (option.id)}
              <option value={option.id}>{option.name}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="{id}-chat">Posting to</label>
          <select
            id="{id}-chat"
            value={chat}
            aria-describedby={chatDeleted ? `${id}-chat-hint` : undefined}
            onchange={(e) => (chat = e.currentTarget.value)}
          >
            <option value="">A new chat each time</option>
            {#each chatChoices as option (option.id)}
              <option value={option.id}>{option.label}</option>
            {/each}
            <!-- It shows, but can't be chosen again. -->
            {#if unlisted}
              <option value={unlisted} disabled>
                {chatDeleted ? "A deleted chat" : "A chat still loading"}
              </option>
            {/if}
          </select>
          {#if chatDeleted}
            <p id="{id}-chat-hint" class="hint">
              The routine's chat was deleted, so each run posts to a new
              chat.
            </p>
          {/if}
        </div>
      </div>
    {/if}
    <div>
      <label class="check">
        <input
          type="checkbox"
          aria-describedby="{id}-auto-hint"
          bind:checked={auto}
        />
        Skip approvals for this routine
      </label>
      <p id="{id}-auto-hint" class="hint check-hint">
        A run always starts at its time. With this on, its actions don't
        wait for your approval, but payments over your wallet budget still
        do.
      </p>
    </div>
    {#if checked && lacking}
      <p class="error-text">{lacking}</p>
    {/if}
    <div class="actions">
      {#if editing}
        <button type="submit">Save</button>
        <button type="button" class="ghost" onclick={stopEditing}>
          Cancel
        </button>
      {:else}
        <button type="submit">Add routine</button>
        {#if adding}
          <button type="button" class="ghost" onclick={stopAdding}>
            Cancel
          </button>
        {/if}
      {/if}
    </div>
  </form>
{:else if adds}
  <button
    type="button"
    class="secondary new-routine"
    bind:this={newButton}
    onclick={startAdding}
  >
    <Icon name="plus" size={16} />
    {bot ? "Add a routine" : "New routine"}
  </button>
{/if}

<style>
  .asks {
    margin-top: calc(-1 * var(--space-2));
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .asks + .asks {
    margin-top: 0;
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .routine {
    display: flex;
    gap: var(--space-4);
    align-items: flex-start;
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .title,
  .prompt {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .title {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  /* Under its name. */
  .prompt {
    color: var(--text-2);
    font-size: var(--fs-sm);
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .routine.off .title {
    color: var(--text-muted);
  }

  .zone {
    margin-top: calc(-1 * var(--space-2));
  }

  .days {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    margin: 0;
    padding: 0;
    border: 0;
  }

  .days legend {
    margin-bottom: var(--space-2);
    padding: 0;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .controls {
    display: flex;
    flex: none;
    gap: var(--space-1);
    align-items: center;
  }

  .controls button {
    color: var(--text-muted);
  }

  .switch {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    min-width: 3.5rem;
    color: var(--text-2);
    font-size: var(--fs-sm);
    cursor: pointer;
  }

  .none {
    color: var(--text-muted);
  }

  .new-routine {
    align-self: flex-start;
  }

  .new {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    margin-top: var(--space-4);
    padding: var(--space-6);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  .new textarea {
    resize: vertical;
  }

  /* Under a checkbox's words, past its box. */
  .check-hint {
    margin: var(--space-1) 0 0 calc(1.125rem + var(--space-3));
  }

  .actions {
    display: flex;
    gap: var(--space-2);
  }

  .row {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr));
    gap: var(--space-3);
  }

  @media (max-width: 639px) {
    .new {
      padding: var(--space-5) var(--space-4);
    }
  }
</style>
