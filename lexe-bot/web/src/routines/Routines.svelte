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
import Select from "../ui/Select.svelte";
import type { Option } from "../ui/select";
import { holdPage, pageOf } from "./holdPage";
import PostingTo from "./PostingTo.svelte";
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
/**
 * The most characters of a name, or of its own chat's, as the core's
 * `Routine::MAX_NAME_CHARS`.
 */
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
/**
 * Where the person had the routine post, in this edit, a chat to make with
 * its name as typed; null while that is as the routine has it.
 */
let picked = $state.raw<RoutineChatView | null>(null);
/** How often the form was filled or emptied, for "Posting to" to start anew. */
let filled = $state(0);
let auto = $state(false);
let checked = $state(false);
/**
 * The routine the form edits, and its schedule's fields as the form showed
 * them, null if it couldn't. The form is in the list, in place of its card.
 */
let editing = $state.raw<{
  routine: RoutineView;
  shown: ScheduleFields | null;
} | null>(null);
/** The routine whose card takes the focus once it shows, after its edit. */
let focusCard: string | null = null;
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
/**
 * "New routine" shows above the list, except with no routines yet, as the
 * form shows at once then. While a routine is edited, in its card's place,
 * the button stays, disabled.
 */
const hasButton = $derived(adds && (!!bot || routines.length > 0));
/** A new routine's form takes the button's place. */
const newOnTop = $derived(hasButton && adding && !editing);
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
/** The choices of when, first to keep a schedule the form can't show. */
const repeats = $derived.by(() => {
  const repeats: Option<Repeat | "kept">[] = [
    { value: "daily", name: "Every day" },
    { value: "weekdays", name: "Weekdays" },
    { value: "weekly", name: "Weekly" },
    { value: "once", name: "Once" },
    { value: "cron", name: "On a cron schedule" },
  ];
  if (!editing || editing.shown) return repeats;
  const own = scheduleLine(describeSchedule(editing.routine.schedule));
  return [{ value: "kept", name: `As it is: ${own}` } as const, ...repeats];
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

/** Where a routine posts, for the user, after "in". */
function chatTitle(posts: RoutineChatView): string {
  switch (posts.kind) {
    case "fresh":
      return "a new chat each time";
    case "own": {
      const own = "a new chat just for this routine";
      return posts.name ? `${own}, "${posts.name}"` : own;
    }
    case "chat": {
      const listed = views.chats.find((c) => c.id === posts.id);
      return listed?.title ?? "a chat still loading";
    }
  }
}

/**
 * The chats "Posting to" offers: the saved ones of the routine's home, by
 * title. Where a title repeats, each adds its last activity's day, and where
 * the day repeats too, the time.
 */
const chatChoices = $derived.by(() => {
  const chats = views.chats.filter(
    (chat) => chat.home === homeId && !chat.incognito,
  );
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

/** Whether "Posting to" offers chat `id`. */
function offers(id: string): boolean {
  return chatChoices.some((choice) => choice.id === id);
}

/** The routine the form edits, as it is now, which a run may change. */
const edited = $derived(
  views.routines.find((r) => r.id === editing?.routine.id) ?? null,
);
/** What the person picked, unless it is a chat deleted since. */
const chosen = $derived(
  picked?.kind === "chat" && !offers(picked.id) ? null : picked,
);
/** Where the form has the routine post. */
const posts = $derived<RoutineChatView>(
  chosen ?? edited?.posts ?? { kind: "fresh" },
);
/** The routine's chat, if it isn't offered, as a first sync hasn't listed it. */
const loading = $derived(
  edited?.posts.kind === "chat" && !offers(edited.posts.id)
    ? edited.posts.id
    : null,
);
/**
 * The routine is to have a chat of its own, with no name given, which its
 * home then titles by the message alone.
 */
const ownUnnamed = $derived(
  edited?.posts.kind === "own" && !edited.posts.name,
);
/** The name a chat made for the routine gets if none is typed. */
const defaultChatName = $derived(
  (!ownUnnamed && name.trim()) || prompt.trim().split("\n", 1)[0].trim(),
);
/** Where a save says the routine posts; null if that is as it was. */
const changedPosts = $derived.by<RoutineChatView | null>(() => {
  if (!chosen) return null;
  let posts = chosen;
  if (posts.kind === "own") {
    const typed = posts.name?.trim();
    const name = typed || (ownUnnamed ? null : defaultChatName);
    posts = { kind: "own", name };
  }
  return postsAlready(posts) ? null : posts;
});

/** Whether the routine the form edits has `posts` already. */
function postsAlready(posts: RoutineChatView): boolean {
  const detail = (p: RoutineChatView) =>
    p.kind === "chat" ? p.id : p.kind === "own" ? p.name : null;
  const own = edited?.posts;
  return own?.kind === posts.kind && detail(own) === detail(posts);
}

/** Takes a pick in "Posting to". One back at the routine's own is none. */
function pick(posts: RoutineChatView) {
  picked = postsAlready(posts) ? null : posts;
}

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
    auto,
  };
  if (!editing) {
    dispatch({
      kind: "save_routine",
      id: null,
      home: homeId,
      enabled: true,
      posts: bot
        ? { kind: "chat", id: bot.id }
        : (changedPosts ?? { kind: "fresh" }),
      ...change,
    });
    stopAdding();
    return;
  }
  // It may have been turned on or off since the edit began, so save the
  // routine as it is now.
  if (edited) saveRoutine(edited, { ...change, posts: changedPosts });
  stopEditing();
}

/** Saves `routine` with `change`, the rest of it as it is. */
function saveRoutine(
  routine: RoutineView,
  change: Partial<Extract<Intent, { kind: "save_routine" }>>,
) {
  const { id, home, schedule, prompt, name, enabled, auto } = routine;
  const kept = { id, home, schedule, prompt, name, enabled, auto };
  dispatch({ kind: "save_routine", posts: null, ...kept, ...change });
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

/**
 * Loads `routine` into the form, from its edit `button`. The form's top
 * comes where its card's was on screen, also as another form above closes,
 * unless its first field would be out of view there.
 */
async function edit(routine: RoutineView, button: HTMLElement) {
  const top = button.closest("li")?.getBoundingClientRect().top;
  const shown = scheduleFields(routine.schedule);
  adding = false;
  editing = { routine, shown };
  prompt = routine.prompt;
  name = routine.name ?? "";
  ({ repeat, date, time, days, expr } = shown ?? {
    ...NEW_FIELDS,
    repeat: "kept",
  });
  home = routine.home;
  picked = null;
  filled += 1;
  auto = routine.auto;
  checked = false;
  await tick();
  promptField?.focus({ preventScroll: true });
  const form = promptField?.closest("form");
  const page = form && pageOf(form);
  if (!promptField || !page || top === undefined) return;
  const moved = form.getBoundingClientRect().top - top;
  if (moved) page.scrollBy(0, moved);
  const field = promptField.getBoundingClientRect();
  const view = page.getBoundingClientRect();
  if (field.top < view.top || field.bottom > view.bottom) {
    promptField.scrollIntoView({ block: "nearest" });
  }
}

/** Ends the edit, for the routine's card to show, its edit button focused. */
function stopEditing() {
  focusCard = editing?.routine.id ?? null;
  editing = null;
  clear();
}

/**
 * Focuses `routine`'s edit button as its card shows again after an edit, and
 * brings the card into view, as its form may have been scrolled past there.
 */
function focusEdited(routine: RoutineView) {
  return (button: HTMLElement) => {
    if (focusCard !== routine.id) return;
    focusCard = null;
    button.focus({ preventScroll: true });
    button.closest("li")?.scrollIntoView({ block: "nearest" });
  };
}

/** Puts every field back as a new routine's form has it. */
function clear() {
  prompt = name = "";
  ({ repeat, date, time, days, expr } = NEW_FIELDS);
  home = "";
  picked = null;
  filled += 1;
  auto = false;
  checked = false;
}

/** Turns `day` on or off for a weekly routine. */
function toggleDay(day: number) {
  days = days.includes(day) ? days.filter((d) => d !== day) : [...days, day];
}

// A routine deleted while the form edits it leaves nothing to edit, nor does
// one gone from this list, which the form is in.
$effect(() => {
  const id = editing?.routine.id;
  if (!id || routines.some((r) => r.id === id)) return;
  stopEditing();
  focusCard = null;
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

{#if newOnTop}
  {@render routineForm()}
{:else if hasButton}
  <button
    type="button"
    class="secondary new-routine"
    disabled={formShown}
    bind:this={newButton}
    onclick={startAdding}
  >
    <Icon name="plus" size={16} />
    {bot ? "Add a routine" : "New routine"}
  </button>
{/if}

{#if routines.length}
  <ul class="list" aria-label={label}>
    {#each routines as routine (routine.id)}
      {@const home = views.homes.find((h) => h.id === routine.home)}
      {@const state = routineState(routine, home)}
      {@const line =
        freeWaitLine(routine, state, home, views.credits) ??
        stateLine(state, homeName(routine.home))}
      {#if routine.id === editing?.routine.id}
        <li>{@render routineForm()}</li>
      {:else}
        <li class={["routine", !routine.enabled && "off"]}>
          <div class="text">
            <p class="title">{routine.name || routine.prompt}</p>
            {#if routine.name}<p class="prompt">{routine.prompt}</p>{/if}
            <p class="muted small when">
              {@render scheduleText(routine.schedule)}{#if !bot}{` · on ${homeName(
                  routine.home,
                )}, in ${chatTitle(routine.posts)}`}{/if}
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
              {@attach focusEdited(routine)}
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
      {/if}
    {/each}
  </ul>
{:else}
  <p class="none">No routines yet.</p>
{/if}

{#snippet routineForm()}
  <form class="new" onsubmit={save} novalidate {@attach holdPage}>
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
        <Select
          id="{id}-repeat"
          label="When"
          value={repeat}
          options={repeats}
          onpick={(next) => (repeat = next)}
        />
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
          <Select
            id="{id}-home"
            label="On"
            value={homeId}
            options={views.homes.map(({ id, name }) => ({ value: id, name }))}
            disabled={!!editing}
            onpick={(next) => {
              home = next;
              // A chat is its home's alone.
              if (picked?.kind === "chat") picked = null;
            }}
          />
        </div>
      </div>
      {#key filled}
        <PostingTo
          {posts}
          chats={chatChoices}
          {loading}
          chatDeleted={!!edited?.chat_deleted}
          defaultName={defaultChatName}
          maxName={MAX_NAME}
          onpick={pick}
        />
      {/key}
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
{/snippet}

{#if formShown && !newOnTop && !editing}
  {@render routineForm()}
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
    /* Brought into view after its edit, it stands off the view's edge. */
    scroll-margin-block: var(--space-3);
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
    padding: var(--space-6);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  /* The form that shows at once, while there are no routines. */
  .none + .new {
    margin-top: var(--space-4);
  }

  .new textarea {
    resize: vertical;
  }

  /* As its card, it stands off the view's edge once brought into view. */
  .list textarea {
    scroll-margin-block: var(--space-3);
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
