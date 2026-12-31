<script lang="ts">
import { type Snippet, tick, untrack } from "svelte";
import type { Block, HomeView } from "../../wasm/lexe_bot_wasm.js";
import { makeBot } from "../bots/makeBot";
import { newBot, sendMessage } from "../bots/newBot.svelte";
import ConnectLine from "../connections/ConnectLine.svelte";
import { type FreeOut, freeLimitFor, needsPlan, standing } from "../credits/out";
import PlanWelcome from "../credits/PlanWelcome.svelte";
import { places } from "../credits/places.svelte";
import { freeTimeLine } from "../credits/plan";
import { openDesktopView } from "../desktop/open";
import { deleteChat } from "../lib/actions";
import {
  effectsAfter,
  endsCutTurn,
  endsTurn,
  foldApprovals,
  foldRepeats,
  foldSteps,
  holders,
  type Line,
  lastReplyAt,
  placeOf,
  replyCosts,
  type Stack,
  type Steps,
  showsNothing,
  tryAgainFrom,
  turnMessageAt,
  versionPlace,
} from "../lib/blocks";
import { now } from "../lib/clock.svelte";
import { demoBuild } from "../lib/demo";
import { timed, waited } from "../lib/format";
import {
  botPath,
  followLink,
  navigate,
  router,
  takeFragment,
} from "../lib/router.svelte";
import { awaitsSync, DEMO_REPLY, dispatch, views } from "../lib/views.svelte";
import DemoSignUp from "../main/DemoSignUp.svelte";
import HaltNotice from "../main/HaltNotice.svelte";
import {
  cantReach,
  computerDeleted,
  homeIcon,
  homeStatus,
  newChatLead,
  waitedFor,
  waitsForCredit,
  wakeLabel,
  wakeNote,
} from "../main/homes";
import HistoryDialog from "../privacy/HistoryDialog.svelte";
import HostFailedLine from "../settings/HostFailedLine.svelte";
import { openSettings } from "../settings/open";
import { ADD_EMAIL, settingsPath } from "../settings/sections";
import { hostFailed } from "../settings/verification";
import BotGhost from "../ui/BotGhost.svelte";
import Ghost from "../ui/Ghost.svelte";
import Icon from "../ui/Icon.svelte";
import Menu from "../ui/Menu.svelte";
import Spinner from "../ui/Spinner.svelte";
import BlockView from "./BlockView.svelte";
import Composer from "./Composer.svelte";
import { finePrint } from "./composer";
import { expanded } from "./expanded.svelte";
import { exportChat } from "./export";
import { FEEDBACK, shareFeedback } from "./feedback";
import { levelIcon, readers } from "./level";
import RenameField from "./RenameField.svelte";
import {
  canStop,
  continueWait,
  routineRunWait,
  SENDING,
  sendWait,
} from "./run";
import StackView from "./StackView.svelte";
import StepsView from "./StepsView.svelte";
import StopButton from "./StopButton.svelte";
import { switched } from "./switched";
import VirtualList from "./VirtualList.svelte";
import { closeViewer, viewerBlocks } from "./viewer.svelte";
import WhoCanRead from "./WhoCanRead.svelte";
import { openLiveView } from "./watch";

/**
 * The open chat, or a new one: its title and menu, its blocks in the list,
 * what the agent is doing, and the composer, which takes files dropped
 * anywhere on the page.
 */
let {
  routed = null,
  menuButton,
}: {
  /** The chat the address names, or null for a new one. */
  routed?: string | null;
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
} = $props();

/** What the agent is doing, after the blocks: a label, and more on it. */
interface Status {
  label: string;
  detail?: string | null;
  /** A line under it, on what the wait asks of the person. */
  note?: string | null;
  /** Something is wrong: an alert, not a spinner. */
  stuck?: boolean;
  /** When the wait it names began (unix ms), to show how long it has run. */
  since?: number | null;
  /**
   * What the user can do about it: wake the home that failed to, or see
   * their credit, for want of which it was refused.
   */
  action?: { kind: "retry"; home: string } | { kind: "credits" };
}

/**
 * A row of the list: a block, at its index in the blocks, calls in a row
 * that did the same thing, a turn's steps, what the agent is doing after
 * them, or the line that says Cloud's server failed a check, before them.
 */
type Row =
  | Line
  | Stack
  | Steps
  | { key: "status"; status: Status }
  | { key: "host-failed" };

const rowKey = (row: Row) => ("block" in row ? row.block.key : row.key);

/** The address names a chat that hasn't opened yet. */
const awaited = $derived(routed !== null && routed !== views.chat?.id);
/**
 * On a new chat's page, the chat the core had open as the page came to it,
 * which it keeps open until this page asks for none. While the address names
 * no chat, any other chat the core opens is one a send from this page made.
 */
const left = $derived(
  routed === null ? untrack(() => views.chat?.id) : undefined,
);
/**
 * The open chat, if it is the one the address asks for: the chat it names,
 * or on a new chat's page any but the one left open, so that the chat a send
 * here makes shows before the address names it.
 */
const chat = $derived(
  awaited || (routed === null && views.chat?.id === left) ? null : views.chat,
);
/** The blocks, each answered approval folded into its tool call's row. */
const folded = $derived(foldApprovals(views.blocks.items));
const blocks = $derived(folded.items);
const lastReply = $derived(lastReplyAt(blocks));
/** The chat's home, or where a new chat goes, unless a chat is awaited. */
const home = $derived<HomeView | undefined>(
  views.homes.find((h) => (chat ? h.id === chat.home : !awaited && h.selected)),
);
const running = $derived(!!chat && chat.run !== "idle");
const halt = $derived(
  home?.state.kind === "halted" ? home.state.halt : null,
);
/** Whether the chat's home is Cloud, whose host failed a check. */
const failed = $derived(hostFailed(views.settings, home));
/** The empty chat's lead, if its home's computer was deleted. */
const deleted = $derived(home ? computerDeleted(home) : null);
const account = $derived(
  views.session?.kind === "ready" ? views.session.account : null,
);
const sync = $derived(account?.sync.state ?? null);
const credits = $derived(views.credits);
const at = $derived(standing(credits));
/** The plan, in a new chat's place, while the account needs it to run. */
const plan = $derived(!chat && needsPlan(at));
/** The sync can't yet say whether the account has had a chat. */
const unsure = $derived(
  account?.sync.first_sync || home?.new_chat.kind === "waiting",
);
/** A first sync lists only the chats made here until it ends. */
const freeTime = $derived(
  account?.sync.first_sync
    ? null
    : freeTimeLine(credits, views.chats.length),
);
const freeOut = $derived(freeLimitFor(credits, home?.kind));
/**
 * The composer waits for the account's standing, and for a chat the address
 * names to open. It gives way to the plan, to a halted home's notice, and
 * to the free tier's limit.
 */
const composes = $derived(
  at !== "unread" && !plan && !halt && !awaited && !freeOut,
);

/** Only a visible opening can mark a send, even when the home has one. */
const opening = $derived(
  !chat && composes && !unsure && !newBot.bot && home?.new_chat.kind === "opening"
    ? home.new_chat
    : null,
);
const drawn = $derived(
  opening && home
    ? { home: home.id, greeting: opening.greeting, paragraphs: opening.paragraphs }
    : null,
);
/** What a new chat's page offers to send: its tasks, or its suggestions. */
const starts = $derived(
  opening?.tasks ??
    (home?.new_chat.kind === "plain" ? home.new_chat.suggestions : []),
);
/**
 * On Cloud, that it goes on without its computer, whose credits are spent,
 * unless the computer was deleted, which the welcome says.
 */
const spent = $derived(
  home?.kind === "cloud" && !deleted
    ? (credits?.free?.computer_spent ?? null)
    : null,
);

/** A turn runs in the open chat that Stop can stop. */
const stoppable = $derived(!!chat && canStop(chat, home));

/** Opens the Credits page with the plan's chooser open. */
function startPlan(e: MouseEvent) {
  places.open.add("plan");
  followLink(e, "/credits");
}

/**
 * The bot the header shows, where the client shows bots: the chat's, with
 * its page, or the one a new chat starts.
 */
const bot = $derived.by(() => {
  if (!views.bots) return null;
  if (chat) {
    if (!chat.bot) return null;
    const { color, shape } = chat.bot;
    return { name: chat.title, color, shape, page: botPath(chat.id) };
  }
  if (awaited || !newBot.bot) return null;
  return { name: newBot.bot.name, ...newBot.bot.ghost, page: null };
});
/** In a bot, whether its last message is a routine's, so the run is too. */
const routineRun = $derived.by(() => {
  if (!bot?.page) return false;
  const last = blocks.findLast((b) => b.content.kind === "user")?.content;
  return last?.kind === "user" && last.routine !== null;
});

/**
 * What a message waiting to be sent shows under it: in a bot, behind a
 * routine's run, what it waits for there.
 */
const sending = $derived.by(() => {
  if (!chat) return null;
  const wait = sendWait(chat, home, credits, sync?.kind === "refused");
  if (wait !== SENDING || !routineRun) return wait;
  return routineRunWait(chat.run, chat.title) ?? SENDING;
});
/** Whether a Continue waiting to be sent shows what it waits for. */
const continueWaits = $derived(continueWait(sending) !== null);

/** What the agent is doing, unless the last block already shows it. */
const status = $derived.by((): Status | null => {
  if (!chat) return null;
  const name = home?.name ?? "its home";
  // Before the agent starts: the server out of reach or out of sync, its
  // home waking, failed to, out of reach, or not yet taking the chat.
  const waiting = chat.pending || chat.run !== "idle";
  if (sync?.kind === "offline" && waiting) {
    return { label: "Offline, retrying", detail: sync.error.message };
  }
  if (sync?.kind === "refused" && waiting) {
    const detail = "This device has stopped syncing";
    return { label: "Not sent", detail, stuck: true };
  }
  // The home's notice, under the list, says why.
  if (chat.run === "halted") return halt && { label: halt.title, stuck: true };
  const since = chat.waiting_since;
  // A stop waiting for the home says so in the wake's place, or the wait's.
  const stopping = chat.run === "stopping" && `Stopping when ${name} wakes`;
  if (home?.state.kind === "waking" && waiting) {
    const label = stopping || `Waking ${name}`;
    const detail = wakeLabel(home);
    return { label, detail, note: wakeNote(home), since };
  }
  const out = home && waiting && waitsForCredit(home, credits);
  if (out) return { ...out, stuck: true, action: { kind: "credits" } };
  if (home?.state.kind === "failed" && home.kind === "cloud" && waiting) {
    const detail = home.state.error.message;
    const label = `Couldn't wake ${name}`;
    const action = { kind: "retry", home: home.id } as const;
    return { label, detail, stuck: true, action };
  }
  const away = home && waiting && cantReach(home);
  if (away) return { ...away, stuck: true };
  if (stopping) return { label: stopping, since };
  if (chat.pending || chat.run === "queued") {
    const detail = home && homeStatus(home, credits).detail;
    const label = `Waiting for ${home ? waitedFor(home) : name}`;
    return { label, detail, since };
  }
  if (chat.run === "idle" || chat.run === "waiting_approval") return null;
  // An answer that began and then stalled is the same wait, so this shows
  // even under a streaming block.
  if (chat.model_quiet) {
    const detail =
      "It can stay silent for minutes. " +
      "Stop to try again or pick another model.";
    return { label: "Still waiting for the model", detail, since };
  }

  const last = blocks.at(-1)?.content;
  const streaming =
    (last?.kind === "assistant" || last?.kind === "reasoning") &&
    last.streaming;
  const calling =
    last?.kind === "tool_call" &&
    (last.status === "running" || last.status === "writing");
  if (streaming || calling) return null;
  if (chat.run === "waking") return { label: `Waking ${name}`, since };
  return { label: chat.run === "tool" ? "Working" : "Thinking", since };
});

/** The blocks as rows: each alone, in a stack, or in a turn's steps. */
const blockRows = $derived(foldSteps(foldRepeats(blocks), running));
/**
 * What each finished request with no steps cost, by the block that shows it.
 */
const costs = $derived(replyCosts(blockRows));

const rows = $derived.by((): Row[] => {
  const rows: Row[] = blockRows.filter(
    (row) => !("block" in row && showsNothing(row.block, continueWaits)),
  );
  if (failed) rows.unshift({ key: "host-failed" });
  if (status) rows.push({ key: "status", status });
  return rows;
});

/** Drops the new bot, and focuses the new chat's heading. */
async function cancelBot() {
  newBot.bot = null;
  await tick();
  welcomeTitle?.focus();
}

/** A message the user sends shows at the end, wherever the list was. */
function onsend() {
  list?.scrollToEnd();
}

/**
 * Goes on from the turn that the block ends: from one cut off with no message
 * of the user's, from one stopped at its bound with "Continue", as if typed.
 */
function goOn({ content }: Block) {
  if (!chat) return;
  if (content.kind === "turn_end" && content.outcome.kind === "cut") {
    dispatch({ kind: "continue", chat: chat.id });
  } else {
    dispatch({ kind: "send", chat: chat.id, text: "Continue", model: null });
  }
  onsend();
}

/** Wakes `home`, whose button goes as it wakes: focus goes to its row. */
function wake(home: string, button: HTMLElement) {
  dispatch({ kind: "wake", home });
  button.closest("p")?.focus();
}

let atEnd = $state(true);
let list = $state<VirtualList<Row>>();
/**
 * The block a search hit opens its chat at, from the address's fragment,
 * until the chat's list takes it.
 */
let jump = $state<{ chat: string; key: string; mark: boolean } | null>(null);
/** The title's field shows, to rename the chat. */
let renaming = $state(false);
/** "Who can read this chat" shows. */
let reading = $state(false);
/** The header's lock, which opens it and takes focus back. */
let lock = $state<HTMLButtonElement>();
const switchedOutside = $derived(
  chat?.model_selection?.outcome.kind === "done" &&
    chat.model_selection.target !== "tee",
);
const exposedHistory = $derived(
  !!chat?.level &&
    chat.level !== "tee" &&
    (chat.model_choices !== undefined || switchedOutside),
);
let welcomeTitle = $state<HTMLElement>();
/** Whether the plan showed, as of the last change. */
let planShown = false;
let composer = $state<HTMLElement>();
let composerView = $state<Composer>();
const held = $derived(composerView?.sendHeld() ?? false);
/** Whether a halted home's notice showed, as of the last change. */
let haltShown = false;
/** The free tier's limit, in the composer's place. */
let freeWhy = $state<HTMLElement>();
/** Whether the composer showed, as of the last change. */
let composed = false;
/** Whether the free tier's limit showed, as of the last change. */
let freeShown = false;
/** Files dragged over the page: the depth of elements they've entered. */
let dragDepth = $state(0);

function draggingFiles(e: DragEvent): boolean {
  return !!e.dataTransfer?.types.includes("Files");
}

function ondragover(e: DragEvent) {
  if (!draggingFiles(e)) return;
  // Else the browser opens a file dropped here in place of the page.
  e.preventDefault();
  if (demoBuild || !composes) e.dataTransfer!.dropEffect = "none";
}

function ondrop(e: DragEvent) {
  if (!draggingFiles(e)) return;
  e.preventDefault();
  dragDepth = 0;
  if (composes) composerView?.attach([...e.dataTransfer!.files]);
}

// When the plan is paid and the welcome takes its place, focus that went
// with the plan goes to the welcome; the payment's toast says it was paid.
$effect(() => {
  if (planShown && !plan && !chat) {
    if (document.activeElement === document.body) welcomeTitle?.focus();
  }
  planShown = plan;
});

// Once the home starts over, the composer takes its notice's place, so
// focus lost with the notice moves to the composer, except on a touch
// screen, where focus would open the keyboard.
$effect(() => {
  const lost = document.activeElement === document.body;
  if (haltShown && !halt && lost && !matchMedia("(pointer: coarse)").matches) {
    composer?.querySelector("textarea")?.focus();
  }
  haltShown = !!halt;
});

// The free tier's limit and the composer take each other's place, and
// focus lost with one goes to the other: to the limit, which says why, and
// back to the box, except on a touch screen, where it would open the
// keyboard.
$effect(() => {
  const lost = document.activeElement === document.body;
  if (composed && freeOut && lost) freeWhy?.focus();
  if (freeShown && composes && lost && !matchMedia("(pointer: coarse)").matches) {
    composer?.querySelector("textarea")?.focus();
  }
  composed = composes;
  freeShown = !!freeOut;
});

// Before the list mounts, which may start at the fragment's block.
$effect.pre(() => {
  if (routed !== null && router.hash) {
    jump = { chat: routed, key: takeFragment(), mark: true };
  }
});

// Which blocks are open or collapsed is the open chat's alone. Each update of
// the chat replaces its view, as when a turn starts, so this follows its id.
// Before the jump below, which may open a stack.
const chatId = $derived(chat?.id);
$effect.pre(() => viewerBlocks(views.blocks.items));
$effect.pre(() => {
  void chatId;
  expanded.clear();
  switched.to = null;
  return closeViewer;
});

// A jump to a block inside a stack or a turn's steps goes to the row that
// holds it, opened, and to the stack inside, opened too. One to a block with
// no row goes to the row in its place.
$effect.pre(() => {
  const to = jump;
  if (!to) return;
  const opened = holders(blockRows, to.key);
  if (!opened.length) {
    const key = placeOf(blockRows, to.key, continueWaits);
    if (key !== to.key) jump = { ...to, key };
    return;
  }
  for (const { key } of opened) expanded.set(key, true);
  jump = { ...to, key: opened[0].key };
});

// After a switch of versions, the message they hang from shows at the top of
// the view, once the version shows. It reads the blocks first, so that each
// of their updates runs it. The core drops a switch asked for while the
// chat's turn is open, so one still waiting then is forgotten.
$effect.pre(() => {
  const items = blocks;
  const to = switched.to;
  if (!chat || to?.chat !== chat.id) return;
  if (chat.run !== "idle") {
    switched.to = null;
    return;
  }
  const message = versionPlace(items, to.node);
  if (message === null) return;
  switched.to = null;
  const key = placeOf(blockRows, message, continueWaits);
  jump = { chat: chat.id, key, mark: false };
});
</script>

<!-- The free tier's limit: why, beside Stop while the open chat's turn can
     be stopped, and the controls its words offer. In a new chat the first
     is solid; in an open chat, which the person came to read, none is. -->
{#snippet freeLimit(out: FreeOut, solid: boolean)}
  <div class="why">
    <p tabindex="-1" bind:this={freeWhy}>{out.why}</p>
    {#if chat && stoppable}<StopButton {chat} />{/if}
  </div>
  {#if out.email || out.plan}
    <div class="controls">
      {#if out.email}
        <a
          class={["button", !solid && "secondary"]}
          href={settingsPath("account")}
          onclick={(e) => openSettings(e, "account", { id: ADD_EMAIL })}
        >
          Add an email address
        </a>
      {/if}
      {#if out.plan}
        <a
          class={["button", (!solid || out.email) && "secondary"]}
          href="/credits"
          onclick={startPlan}
        >
          Start the plan
        </a>
      {/if}
    </div>
  {/if}
{/snippet}

<!-- Dropping files is a shortcut; the composer's button attaches by
     keyboard. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- biome-ignore lint/a11y/noStaticElementInteractions: as above. -->
<div
  class="chat-page glow"
  ondragenter={(e) => draggingFiles(e) && dragDepth++}
  ondragleave={() => dragDepth && dragDepth--}
  {ondragover}
  {ondrop}
>
  {#if !demoBuild && dragDepth && composes}
    <div class="drop" aria-hidden="true">
      <Icon name="paperclip" size={28} />
      Drop files to attach to your message
    </div>
  {/if}
  <header class="chat-head">
    {@render menuButton?.()}
    {#if chat && renaming}
      <RenameField {chat} ondone={() => (renaming = false)} />
    {:else}
      <h1 class="title">
        {#if bot?.page}
          {@const page = bot.page}
          <a
            class="bot"
            href={page}
            title="Bot settings"
            onclick={(e) => followLink(e, page)}
          >
            <BotGhost color={bot.color} shape={bot.shape} size={24} />
            <span class="name">{bot.name}</span>
          </a>
        {:else if bot}
          <span class="bot">
            <BotGhost color={bot.color} shape={bot.shape} size={24} />
            <span class="name">New bot: {bot.name}</span>
          </span>
        {:else}
          {chat ? chat.title : awaited ? "Chat" : "New chat"}
        {/if}
      </h1>
      {#if chat?.level}
        <button
          bind:this={lock}
          type="button"
          class={["ghost sm level", exposedHistory ? "exposed" : "icon"]}
          aria-label="Who can read this chat: {readers(chat.level)}"
          title="Who can read this chat"
          onclick={() => (reading = true)}
        >
          <Icon name={levelIcon(chat.level)} size={16} />
          {#if exposedHistory}
            Outside a TEE
          {/if}
        </button>
      {/if}
      {#if bot && !bot.page}
        <button
          type="button"
          class="ghost sm"
          aria-label="Cancel the new bot"
          onclick={cancelBot}
        >
          Cancel
        </button>
      {/if}
      {#if chat}
        <button
          type="button"
          class="ghost icon sm rename-chat"
          aria-label={bot ? "Rename bot" : "Rename chat"}
          title="Rename"
          onclick={() => (renaming = true)}
        >
          <Icon name="pencil" size={16} />
        </button>
      {/if}
    {/if}
    {#if home}
      <span class="where" class:movable={!!chat} title="Where this chat runs">
        <Icon name={homeIcon(home)} size={14} />
        {home.name}
      </span>
    {/if}
    <div class="actions">
      {#if chat?.browser}
        <button
          type="button"
          class="ghost sm tool"
          aria-label="See the agent's browser"
          title="Browser"
          onclick={() => openLiveView(chat.id, chat.home, false)}
        >
          <Icon name="eye" size={16} />
          <span>Browser</span>
        </button>
      {/if}
      {#if chat && home?.kind === "cloud"}
        <button
          type="button"
          class="ghost sm tool"
          aria-label="Desktop"
          title="Desktop"
          onclick={(e) => void openDesktopView(home.id, e.currentTarget)}
        >
          <Icon name="monitor" size={16} />
          <span>Desktop</span>
        </button>
      {/if}
      {#if chat}
        <Menu label="Chat actions">
          {#if home}
            <p class="menu-where">
              <Icon name={homeIcon(home)} size={16} /> Runs on {home.name}
            </p>
            <hr />
          {/if}
          <button
            type="button"
            role="menuitem"
            onclick={() =>
              dispatch({ kind: "fork", chat: chat.id, node: null })}
          >
            <Icon name="branch" size={16} /> New chat on this home
          </button>
          {#if views.bots && chat.bot}
            <button
              type="button"
              role="menuitem"
              onclick={() => navigate(botPath(chat.id))}
            >
              <Icon name="settings" size={16} /> Bot settings
            </button>
          {:else if views.bots}
            <button
              type="button"
              role="menuitem"
              onclick={() => makeBot(chat)}
            >
              <Icon name="bot" size={16} /> Make this a bot
            </button>
          {/if}
          {#if chat.held}
            <button
              type="button"
              role="menuitem"
              onclick={() => exportChat(chat.id)}
            >
              <Icon name="download" size={16} /> Export
            </button>
          {/if}
          {#if account?.sends_feedback}
            <button
              type="button"
              role="menuitem"
              onclick={() => shareFeedback(chat)}
            >
              <Icon name="send" size={16} />
              {FEEDBACK.action}
            </button>
          {/if}
          <hr />
          <button
            type="button"
            role="menuitem"
            class="danger"
            onclick={() => deleteChat(chat)}
          >
            <Icon name="trash" size={16} /> Delete
          </button>
        </Menu>
      {/if}
    </div>
  </header>

  <div class="body">
    {#if chat}
      {#key chat.id}
        {#snippet line({ block, at }: Line)}
          <BlockView
            {block}
            chat={chat.id}
            {running}
            {sending}
            endsTurn={endsTurn(blocks, at)}
            lastReply={at === lastReply || endsCutTurn(blocks, at)}
            cost={costs.get(block.key) ?? null}
            effectsAfter={() => effectsAfter(blocks, at)}
            effectsAfterMessage={() =>
              effectsAfter(blocks, turnMessageAt(blocks, at))}
            answer={block.content.kind === "tool_call"
              ? folded.answers.get(block.content.node)
              : undefined}
            turnMessage={block.content.kind === "turn_end"
              ? tryAgainFrom(blocks, at)
              : null}
            oncontinue={at === blocks.length - 1 ? () => goOn(block) : null}
            sends={!freeOut && !held}
          />
        {/snippet}
        <VirtualList
          bind:this={list}
          items={rows}
          key={rowKey}
          label="Messages"
          bind:atEnd
          bind:jump={
            () => (jump?.chat === chat.id ? jump : null),
            () => (jump = null)
          }
        >
          {#snippet row(row)}
            {#if "block" in row}
              {@render line(row)}
            {:else if "lines" in row}
              <StackView stack={row} {line} />
            {:else if "rows" in row}
              <StepsView steps={row} {line} />
            {:else if row.key === "host-failed"}
              <p class="host-failed-row"><HostFailedLine /></p>
            {:else}
              {@const { label, detail, note, stuck, action, since } =
                row.status}
              {@const clock = since == null ? null : waited(since, now())}
              {@const figure =
                chat.cost && !stuck ? `about ${chat.cost.credits}` : null}
              {@const after = [clock, figure].filter((part) => part !== null)}
              <p class={["run", stuck && "stuck"]} tabindex="-1">
                {#if stuck}
                  <Icon name="alert" size={14} />
                {:else}
                  <Spinner size={14} />
                {/if}
                <span>
                  <span class={[!stuck && "shimmer"]}>
                    {label}{after.length
                      ? ` · ${after.join(" · ")}`
                      : stuck
                        ? ""
                        : "…"}
                  </span>
                  {#if detail}<span class="muted detail">{detail}</span>{/if}
                  {#if note}<span class="muted note">{note}</span>{/if}
                </span>
                {#if action?.kind === "retry"}
                  <button
                    type="button"
                    class="secondary sm"
                    onclick={(e) => wake(action.home, e.currentTarget)}
                  >
                    Try again
                  </button>
                {:else if action?.kind === "credits"}
                  <a
                    class="button secondary sm"
                    href="/credits"
                    onclick={(e) => followLink(e, "/credits")}
                  >
                    See your credit
                  </a>
                {/if}
              </p>
            {/if}
          {/snippet}
        </VirtualList>
      {/key}
    {:else if halt && home}
      <div class="welcome">
        <h2>{halt.title}</h2>
        <HaltNotice home={home.id} {halt} />
      </div>
    {:else if credits && !awaited && needsPlan(at)}
      <div class="welcome">
        <PlanWelcome {credits} need={at} {deleted} />
      </div>
    {:else if freeOut && !awaited}
      <!-- The free tier's limit stands in the welcome's place. -->
      <div class="welcome free-out" role="status">
        {#if deleted}
          <p class="muted">{deleted}</p>
        {/if}
        {#if failed}
          <p><HostFailedLine /></p>
        {/if}
        {@render freeLimit(freeOut, true)}
      </div>
    {:else if !credits || awaited || unsure}
      <!-- Quiet until the account's standing says what invites a message,
           until a chat the address names opens, and while the sync can't
           yet say whether the account has had a chat. -->
      <div class="welcome" aria-busy="true">
        {#if sync?.kind === "offline"}
          <p class="muted">{sync.error.message}</p>
        {:else if routed !== null && awaitsSync(routed)}
          <p class="muted">Loading chats…</p>
        {:else}
          <span class="sr-only">Loading</span>
        {/if}
      </div>
    {:else}
      <div class="welcome">
        {#if opening}
          <!-- The agent's opening message, which a first chat starts from. -->
          <div class="opening">
            <h2 tabindex="-1" bind:this={welcomeTitle}>
              <Ghost />{opening.greeting}
            </h2>
            {#each opening.paragraphs as text (text)}<p>{text}</p>{/each}
          </div>
        {:else}
          <h2 tabindex="-1" bind:this={welcomeTitle}>What should we do?</h2>
        {/if}
        {#if deleted}
          <p class="muted">{deleted}</p>
        {:else if at === "out"}
          <p class="muted">
            {credits.why_out_message}
            <a href="/credits" onclick={(e) => followLink(e, "/credits")}>
              See your credit
            </a>
          </p>
        {:else if spent}
          <p class="muted">{spent.words}</p>
        {:else if !opening}
          <p class="muted">{newChatLead(home)}</p>
        {/if}
        {#if spent?.offers_plan}
          <div class="spent">
            <a class="button" href="/credits" onclick={startPlan}>
              Start the plan
            </a>
          </div>
        {/if}
        {#if failed}
          <p><HostFailedLine /></p>
        {/if}
        {#if freeTime}
          <p>{freeTime}</p>
        {/if}
        <ul class="suggestions">
          {#each starts as text (text)}
            <li>
              <button
                type="button"
                class="secondary"
                disabled={held}
                onclick={() => sendMessage({ chat: null, text, model: null, ...composerView?.picks() }, drawn)}
              >
                {text}
              </button>
            </li>
          {/each}
        </ul>
        {#if opening && home && drawn && !held}
          {#key JSON.stringify(drawn)}
            <ConnectLine
              {home}
              opening={drawn}
              line={opening.connect}
              picks={composerView?.picks()}
              onlost={() => welcomeTitle?.focus()}
            />
          {/key}
        {/if}
      </div>
    {/if}
  </div>

  <!-- A row of its own, which no message runs under. -->
  {#if chat && !atEnd}
    <div class="jump">
      <button
        type="button"
        class="secondary icon"
        aria-label="Scroll to the bottom"
        onclick={() => list?.scrollToEnd("smooth")}
      >
        <Icon name="arrow-down" size={18} />
      </button>
    </div>
  {/if}

  {#if chat && halt && home}
    <div class="foot">
      <HaltNotice home={home.id} {halt} />
    </div>
  {:else if chat && freeOut}
    <div class="foot free-out" role="status">
      {@render freeLimit(freeOut, false)}
    </div>
  {:else if composes}
    <div class="foot" bind:this={composer}>
      {#if chat && spent}
        <div class="spent" role="status">
          <p>{spent.words}</p>
          {#if spent.offers_plan}
            <a class="button secondary sm" href="/credits" onclick={startPlan}>
              Start the plan
            </a>
          {/if}
        </div>
      {/if}
      {#if credits?.free?.low}
        <p class="low" role="status">{timed(credits.free.low)}</p>
      {/if}
      <Composer {chat} opening={drawn} bind:this={composerView} {onsend} />
      {#if demoBuild}
        {#if views.demoReplyPath === router.path}
          <div class="demo-reply">
            <p>{DEMO_REPLY}</p>
            <DemoSignUp />
          </div>
        {/if}
      {:else}
        <p class="fine">{finePrint(views.settings)}</p>
      {/if}
    </div>
  {/if}

  {#if reading && exposedHistory}
    <HistoryDialog
      switched={switchedOutside}
      opener={lock}
      onclose={() => (reading = false)}
    />
  {:else if reading && chat?.level}
    <WhoCanRead
      level={chat.level}
      {home}
      opener={lock}
      onclose={() => (reading = false)}
    />
  {/if}
</div>

<style>
  .chat-page {
    --glow: var(--chat-centre);
    --glow-at: 75% 75% at 50% 46%;
    --md-fill: var(--chat-fill);
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
  }

  /* A table on the light theme's shaded centre stays white. */
  :global(:root[data-theme="light"]) .chat-page :global(.table-scroll) {
    background-color: var(--surface);
  }

  /* Over the page while files are dragged over it. */
  .drop {
    position: absolute;
    inset: var(--space-3);
    z-index: 10;
    display: grid;
    gap: var(--space-2);
    place-content: center;
    justify-items: center;
    border: 2px dashed var(--border-strong);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--bg) 88%, transparent);
    color: var(--text-strong);
    font-weight: var(--fw-label);
    pointer-events: none;
  }

  .chat-head {
    container: chat-head / inline-size;
    display: flex;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-3) 0 var(--space-5);
    flex: none;
  }

  .title {
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bot {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: inherit;
    text-decoration: none;
  }

  .bot .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  a.bot:hover {
    text-decoration: underline;
  }

  /* The title's colour, at the title's size. */
  .level {
    position: relative;
    color: inherit;
  }

  .exposed {
    flex: none;
    gap: var(--space-1);
    padding-inline: var(--space-1);
    font-weight: var(--fw-label);
  }

  /* Quieter than the title it follows, until hovered. */
  .rename-chat:not(:hover) {
    color: var(--text-muted);
  }

  .chat-head :global(.rename) {
    max-width: 24rem;
  }

  .where {
    display: inline-flex;
    flex: none;
    gap: var(--space-1);
    align-items: center;
    padding: 0 var(--space-2);
    height: 1.5rem;
    border-radius: var(--radius-pill);
    background: var(--chat-fill);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  .actions {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    margin-left: auto;
  }

  /* The chat's home, atop its menu in a narrow chat: a line, not an action. */
  .menu-where {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    height: 2.25rem;
    padding: 0 var(--space-3);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  /* Below 40rem including the header's padding, move the home to the
     menu and leave the title room beside the icons. */
  @container chat-head (width < 38rem) {
    .where.movable,
    .tool span {
      display: none;
    }

    button.tool {
      width: 2rem;
      padding: 0;
      border-radius: var(--radius);
    }
  }

  @container chat-head (width >= 38rem) {
    .menu-where,
    .menu-where + hr {
      display: none;
    }
  }

  .body {
    position: relative;
    flex: 1;
    min-height: 0;
  }

  .run {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    outline: none;
    max-width: var(--w-chat);
    margin: 0 auto;
    padding: 0 var(--gutter) var(--space-5);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .host-failed-row {
    max-width: var(--w-chat);
    margin: 0 auto;
    padding: 0 var(--gutter) var(--space-4);
    text-align: center;
  }

  .run.stuck > :global(svg) {
    flex: none;
    color: var(--bad);
  }

  .run.stuck .detail,
  .run .note {
    display: block;
  }

  .jump {
    display: flex;
    flex: none;
    justify-content: center;
    width: 100%;
    max-width: calc(var(--w-chat) + 2 * var(--gutter));
    margin: 0 auto;
    padding: var(--space-2) var(--gutter);
    animation: fade-in var(--dur) var(--ease);
  }

  .jump button {
    border-radius: 50%;
    background: var(--surface);
  }

  /* The welcome, or the plan in its place, which may run past the page. */
  .welcome {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    /* Centered, but a plan taller than the page would lose its top, so
     * `safe` keeps the top in reach where the browser takes it. */
    justify-content: center;
    /* biome-ignore lint/suspicious/noDuplicateProperties: as above. */
    justify-content: safe center;
    height: 100%;
    max-width: var(--w-chat);
    margin: 0 auto;
    padding: var(--space-8) var(--gutter);
    overflow-y: auto;
  }

  .welcome :global(h2) {
    outline: none;
    font-size: var(--fs-2xl);
    font-weight: 650;
    letter-spacing: -0.025em;
  }

  .welcome p {
    max-width: 32rem;
  }

  .demo-reply {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-3);
    align-items: center;
    padding: var(--space-2) 0;
    font-size: var(--fs-sm);
  }

  /* As a reply of the agent's reads, its first line bold, with the ghost
   * before it as in the wordmark (app.css). */
  .opening {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .welcome .opening h2 {
    color: var(--text-strong);
    font-size: var(--fs-lg);
    font-weight: var(--fw-strong);
    letter-spacing: normal;
  }

  .welcome .opening h2 :global(svg) {
    height: 1.167em;
    margin-block: -0.25em;
    margin-inline-end: var(--space-2);
    vertical-align: -0.2em;
  }

  .suggestions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: var(--space-3) 0 0;
    padding: 0;
    list-style: none;
  }

  .suggestions button {
    height: auto;
    min-height: 2.5rem;
    padding: var(--space-2) var(--space-4);
    border-radius: var(--radius-lg);
    font-weight: var(--fw-label);
    text-align: left;
    white-space: normal;
  }

  .foot {
    flex: none;
    width: 100%;
    max-width: calc(var(--w-chat) + 2 * var(--gutter));
    margin: 0 auto;
    padding: 0 var(--gutter) calc(var(--space-2) + env(safe-area-inset-bottom));
  }

  .free-out {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    align-items: center;
    color: var(--text-2);
    text-align: center;
    text-wrap: pretty;
  }

  .foot.free-out {
    padding-top: var(--space-3);
  }

  .free-out .why {
    display: flex;
    gap: var(--space-3);
    align-items: center;
  }

  .free-out .why p {
    outline: none;
  }

  .free-out .controls {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    justify-content: center;
  }

  /* Cloud goes on without its computer. */
  .spent {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-3);
    align-items: center;
  }

  .foot .spent {
    justify-content: center;
    padding: var(--space-2) 0;
    color: var(--text-2);
    font-size: var(--fs-sm);
    text-align: center;
    text-wrap: pretty;
  }

  .low {
    margin-bottom: var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-align: center;
    text-wrap: pretty;
  }

  .fine {
    margin-top: var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-align: center;
  }

  @media (max-width: 879px) {
    .chat-head {
      padding-left: var(--space-2);
    }
  }

  @media (max-width: 639px) {
    .fine {
      display: none;
    }

    /* A finger's reach. */
    .free-out .button,
    .spent .button {
      height: 2.75rem;
    }

    .free-out :global(.stop) {
      width: 2.75rem;
      height: 2.75rem;
    }

    .level {
      flex: none;
    }

    /* A 44 px tap, into the gap beside it, at the same drawn size: 7 px
       past each side of the 30 px inside the button's border. */
    .level::after {
      content: "";
      position: absolute;
      inset: -7px;
    }

    .foot {
      padding-bottom: calc(var(--space-2) + env(safe-area-inset-bottom));
    }
  }
</style>
