<script lang="ts">
import { tick } from "svelte";
import type {
  AccountView,
  ChatSummary,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { botRows, botsOf, moved, pinnedIds } from "../bots/bots";
import { makeBot } from "../bots/makeBot";
import { newBot, startBot } from "../bots/newBot.svelte";
import { exportChat } from "../chat/export";
import { FEEDBACK, shareFeedback } from "../chat/feedback";
import RenameField from "../chat/RenameField.svelte";
import { chatMarker } from "../chat/run";
import { openDesktopView } from "../desktop/open";
import { deleteChat, endIncognito, signOut } from "../lib/actions";
import { demoBuild, demoStoryPath } from "../lib/demo";
import { device } from "../lib/device.svelte";
import {
  botPath,
  chatPath,
  followLink,
  navigate,
  router,
} from "../lib/router.svelte";
import { dispatch, startIncognito, views } from "../lib/views.svelte";
import HostFailedLine from "../settings/HostFailedLine.svelte";
import { notificationPermission } from "../settings/notificationPermission.svelte";
import { openSettings, settingsDestination } from "../settings/open";
import { settingsAttention } from "../settings/overview";
import { homeTitle, settingsPath } from "../settings/sections";
import { hostFailed } from "../settings/verification";
import AccountNumber from "../ui/AccountNumber.svelte";
import BotGhost from "../ui/BotGhost.svelte";
import ClientBadge from "../ui/ClientBadge.svelte";
import DeploymentTag from "../ui/DeploymentTag.svelte";
import Ghost from "../ui/Ghost.svelte";
import Icon from "../ui/Icon.svelte";
import Menu from "../ui/Menu.svelte";
import Spinner from "../ui/Spinner.svelte";
import ChatSearch from "./ChatSearch.svelte";
import HaltNotice from "./HaltNotice.svelte";
import {
  diskRow,
  homeAsks,
  homeIcon,
  pairShown,
  sidebarStatus,
} from "./homes";
import PairForm from "./PairForm.svelte";
import SidebarStrip from "./SidebarStrip.svelte";
import type { NavLink, StripTarget } from "./sidebar";
import UpdateNotice from "./UpdateNotice.svelte";

/**
 * The bots, the search of the chats, "New chat", "New bot" where the client
 * shows bots, and the chats (each running or waiting marked, and an incognito
 * one by a mask), the homes and their state, the credit, "Share feedback"
 * where the client can send it, and the account's menu. In the drawer, each
 * home has one line, which opens it in Settings, and the cloud home's
 * Desktop. Collapsed, a strip of buttons (`SidebarStrip`) stands in its
 * place, and what the open sidebar holds, such as its scroll and a code half
 * typed, waits out of sight and reach.
 */
let {
  account,
  current,
  page,
  collapsed = false,
  onnavigate,
  onclose,
}: {
  account: AccountView;
  /** The open chat, or the one about to open; null for a new chat. */
  current: string | null;
  /** The page showing, to mark its link. */
  page:
    | "chat"
    | "settings"
    | "routines"
    | "bots"
    | "bot"
    | "files"
    | "credits"
    | "other";
  /** Whether the strip stands in its place. */
  collapsed?: boolean;
  /** Called once a link is followed, to close the drawer. */
  onnavigate: () => void;
  /** Shows a close button, in the drawer. */
  onclose?: () => void;
} = $props();

const id = $props.id();
let root: HTMLElement;
/** How this device's copy of the log stands; a refusal shows elsewhere. */
const sync = $derived(account.sync.state);
/** The chat being renamed. */
let renaming = $state<string>();
/** The home whose pairing form shows. */
let pairing = $state<string>();
/** The bots above the chats, where the client shows bots. */
const bots = $derived(views.bots ? botsOf(views.chats) : []);
const rows = $derived(botRows(bots));
const pinned = $derived(pinnedIds(bots));
/** The chats in the chats' rows: where the client shows bots, the rest. */
const chats = $derived(
  views.bots ? views.chats.filter((chat) => !chat.bot) : views.chats,
);
const stories = $derived(demoBuild ? views.demoPlayback?.chats : undefined);

function storyPath(chat: string): string | null {
  const index = stories?.indexOf(chat) ?? -1;
  return index < 0 ? null : demoStoryPath(index);
}

/**
 * The link to the routines: the Routines page's, or, where the client shows
 * bots, the Bots page's while no bot's row leads there, for the routines in
 * no bot.
 */
const attention = $derived(settingsAttention(
  views.settings?.overview,
  device.notify && notificationPermission() === "denied",
));
const routinesLink = $derived(
  !views.bots ? "/routines" : !bots.length && views.routines.length ? "/bots" : null,
);
/** The links to the account's pages, above the chats. */
const links = $derived<NavLink[]>([
  ...(routinesLink
    ? [
        {
          href: routinesLink,
          icon: "clock" as const,
          label: "Routines",
          current: page === "routines" || page === "bots",
        },
      ]
    : []),
  {
    href: "/files",
    icon: "folder",
    label: "Files",
    current: page === "files",
  },
]);
/** Whether a new chat shows, or a new bot's, which starts as one. */
const newOpen = $derived(current === null && page === "chat");
/** What the sync's state says at the foot, if anything. */
const syncLabel = $derived(
  sync.kind === "connecting"
    ? "Connecting"
    : sync.kind === "offline"
      ? "Offline, retrying"
      : null,
);
/** The pinned bot being dragged to another place among them. */
let dragged = $state<string | null>(null);
/** The chat open, which "Share feedback" offers, unless it is incognito. */
const openChat = $derived(
  page === "chat"
    ? views.chats.find((chat) => chat.id === current && !chat.incognito)
    : null,
);
/** Whether the home that new chats go to offers incognito chats. */
const offersIncognito = $derived(
  views.homes.some((home) => home.selected && home.incognito),
);
/**
 * The bot whose row takes focus once `shown` says the rows show what was
 * asked of it, or, if it left the rows, the row at `place`. A change that
 * doesn't show within 5 s takes no focus.
 */
let refocus = $state.raw<{
  chat: string;
  place: number;
  shown: () => boolean;
} | null>(null);

$effect(() => {
  if (!refocus?.shown()) return;
  const { chat, place } = refocus;
  refocus = null;
  const links = root.querySelectorAll<HTMLElement>(".bots > li > a");
  const row = [...links].find((link) => link.dataset.chat === chat);
  (row ?? links[Math.min(place, links.length - 1)])?.focus();
});

function go(path: string, back?: string) {
  navigate(path, { back });
  onnavigate();
}

function follow(e: MouseEvent, path: string) {
  if (followLink(e, path)) onnavigate();
}

/** Opens a new chat, and drops a new bot that waits for its first message. */
function newChat(e: MouseEvent) {
  newBot.bot = null;
  follow(e, "/");
}

function newIncognito() {
  newBot.bot = null;
  startIncognito();
  onnavigate();
}

/** Shows an incognito chat, which has no address for a link to name. */
function showIncognito(chat: string) {
  navigate("/", { incognito: chat });
  onnavigate();
}

/** Collapses the sidebar, and focuses the strip's button that expands it. */
async function collapse() {
  device.setSidebarCollapsed(true);
  await tick();
  root.querySelector<HTMLElement>(".strip .sidebar-toggle")?.focus();
}

/**
 * Expands the sidebar, and focuses in it what the strip's button stands for:
 * the button that collapses it, the search box, or a home's row, scrolled to.
 */
async function expand(to: StripTarget) {
  device.setSidebarCollapsed(false);
  await tick();
  if (to === "toggle") {
    // Without a scroll to it, as the sidebar opens scrolled as it was left.
    root
      .querySelector<HTMLElement>(".open .sidebar-toggle")
      ?.focus({ preventScroll: true });
    return;
  }
  if (to === "search") {
    root.querySelector<HTMLElement>(".open input[type=search]")?.focus();
    return;
  }
  const home = root.querySelector(`[data-home="${CSS.escape(to.home)}"]`);
  home?.scrollIntoView({ block: "nearest" });
  const row = home?.querySelector<HTMLElement>(".home-row");
  row?.focus({ preventScroll: true });
}

/** Ends renaming a chat, and focuses its row again. */
async function renamed(chat: string) {
  renaming = undefined;
  await tick();
  root.querySelector<HTMLElement>(`[data-chat="${chat}"]`)?.focus();
}

/** Follows the link to Settings' Homes, and focuses the element `id` there. */
function showHome(e: MouseEvent, id: string) {
  return openSettings(e, "homes", { id, onfollow: onnavigate });
}

/** Focuses bot `chat`'s row, or the row at its `place`, once `shown`. */
function focusOnceShown(chat: string, place: number, shown: () => boolean) {
  const target = { chat, place, shown };
  refocus = target;
  setTimeout(() => {
    if (refocus === target) refocus = null;
  }, 5_000);
}

function pin(chat: string, pin: boolean) {
  const kept = { name: null, color: null, shape: null };
  dispatch({ kind: "set_bot", chat, ...kept, pin });
  const place = rows.findIndex((row) => row.id === chat);
  focusOnceShown(chat, place, () => pinned.includes(chat) === pin);
}

/** Moves the pinned bot `chat` to `place` among the pinned bots. */
function reorder(chat: string, place: number) {
  dispatch({ kind: "order_bots", bots: moved(pinned, chat, place) });
  focusOnceShown(chat, place, () => pinned.indexOf(chat) === place);
}

/** Makes `chat` a bot, and focuses its row as it shows among the bots. */
async function makeBotOf(chat: ChatSummary) {
  if (!(await makeBot(chat))) return;
  // Behind "All N bots" if not in the rows: the last row.
  focusOnceShown(chat.id, Infinity, () => bots.some((b) => b.id === chat.id));
}

/**
 * Starts a drag of the bot `chat` if it `moves`. A drag of a row's link, which
 * drags by itself, bubbles here from any row.
 */
function ondragstart(e: DragEvent, chat: string, moves: boolean) {
  if (!moves) return;
  dragged = chat;
  e.dataTransfer?.setData("text/plain", chat);
  if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
}

/** A dragged bot may drop on the row of a bot that `moves`. */
function ondragover(e: DragEvent, moves: boolean) {
  if (dragged && moves) e.preventDefault();
}

function ondrop(e: DragEvent, chat: string, moves: boolean) {
  if (!dragged || !moves) return;
  e.preventDefault();
  if (dragged !== chat) reorder(dragged, pinned.indexOf(chat));
  dragged = null;
}

/** Wakes `home`, whose button goes as it wakes: focus goes to its row. */
function wake(home: HomeView, button: HTMLElement) {
  dispatch({ kind: "wake", home: home.id });
  button.closest("li")?.querySelector<HTMLElement>(".home-row")?.focus();
}
</script>

{#snippet markers(chat: ChatSummary)}
  {@const marker = chatMarker(chat)}
  {@const home = views.homes.find((home) => home.id === chat.home)}
  {#if chat.unread}
    <span class="marker new" title="New reply">
      <span class="dot" aria-hidden="true"></span>
      <span class="sr-only">(new reply)</span>
    </span>
  {/if}
  {#if marker === "pending"}
    <span class="marker" title="Waiting for the chat's home">
      <Icon name="clock" size={14} />
      <span class="sr-only">(waiting for the chat's home)</span>
    </span>
  {:else if marker === "you"}
    <span class="marker you" title="Waiting for you">
      <span class="dot" aria-hidden="true"></span>
      <span class="sr-only">(waiting for you)</span>
    </span>
  {:else if marker === "working"}
    <span class="marker running" title="Working">
      <Spinner size={12} />
      <span class="sr-only">(working)</span>
    </span>
  {/if}
  <!-- On a computer of the user's, rather than on Cloud. -->
  {#if home?.kind === "machine"}
    <span class="marker computer" title={home.name}>
      <Icon name={homeIcon(home)} size={14} />
      <span class="sr-only">({home.name})</span>
    </span>
  {/if}
{/snippet}

{#snippet restartHint(restart: string | null)}
  {#if restart}
    <span class="marker restart">
      <Icon name="play" size={14} />
      <span>Play<span class="sr-only">{" from the start"}</span></span>
    </span>
  {/if}
{/snippet}

<!-- The account's button and its menu. In the strip, the button is its icon,
with a mark for what the open sidebar says of Settings and the sync. -->
{#snippet accountMenu(inStrip: boolean)}
  {@const prefix = inStrip ? `${id}-strip` : id}
  {@const needsAttention = attention.length
    ? `${prefix}-attention`
    : undefined}
  {@const syncState = inStrip && syncLabel ? `${prefix}-sync` : undefined}
  {#if needsAttention}
    <span id={needsAttention} hidden>Needs your attention</span>
  {/if}
  {#if syncState}
    <span id={syncState} hidden>{syncLabel}</span>
  {/if}
  <Menu
    label="Account"
    triggerDescriptionId={[needsAttention, syncState]
      .filter(Boolean)
      .join(" ") || undefined}
    triggerClass="ghost account{page === 'settings' ? ' current' : ''}"
  >
    {#snippet trigger()}
      <span class="avatar"><Icon name="key" size={14} /></span>
      {#if inStrip}
        {#if needsAttention || syncState}
          <span
            class={["account-mark dot", !needsAttention && sync.kind]}
            aria-hidden="true"
          ></span>
        {/if}
      {:else}
        <span class="account-text">
          <span class="account-label">
            Account
            {#if attention.length}
              <span class="settings-dot" aria-hidden="true" title="Settings needs your attention"></span>
            {/if}
          </span>
          <span class="mono"><AccountNumber number={account.number} /></span>
        </span>
        <Icon name="more" size={18} />
      {/if}
    {/snippet}
    <button
      type="button"
      role="menuitem"
      aria-describedby={needsAttention}
      onclick={() => go(settingsPath(), page === "chat" ? router.path + router.hash : undefined)}
    >
      <Icon name="settings" size={16} /> Settings
      {#if attention.length}
        <span class="settings-dot" aria-hidden="true"></span>
      {/if}
    </button>
    <button
      type="button"
      role="menuitem"
      onclick={() => dispatch({ kind: "lock" })}
    >
      <Icon name="lock" size={16} /> Lock
    </button>
    <hr />
    <button type="button" role="menuitem" onclick={() => signOut(account.email)}>
      <Icon name="log-out" size={16} /> Sign out
    </button>
  </Menu>
{/snippet}

<!-- The drawer, which has a Close, lies over a dimmed page: no glow. -->
<nav
  class={["sidebar", !onclose && "glowing"]}
  aria-label="Chats and homes"
  bind:this={root}
>
  {#if collapsed}
    <!-- In place of the open sidebar, which stays as it was under `inert`. -->
    <SidebarStrip
      {links}
      newOpen={newOpen && !newBot.bot}
      creditsOpen={page === "credits"}
      onfollow={follow}
      onnewchat={newChat}
      onexpand={expand}
    >
      {#snippet account()}{@render accountMenu(true)}{/snippet}
    </SidebarStrip>
  {/if}
  <div class="open" inert={collapsed}>
    <div class="head">
      <a class="wordmark" href="/" onclick={(e) => follow(e, "/")}>
        <Ghost />lexe.bot<DeploymentTag />
      </a>
      {#if onclose}
        <button
          type="button"
          class="ghost icon"
          aria-label="Close"
          onclick={onclose}
        >
          <Icon name="x" size={20} />
        </button>
      {:else}
        <button
          type="button"
          class="ghost sm sidebar-toggle"
          aria-label="Collapse sidebar"
          title="Collapse sidebar"
          onclick={collapse}
        >
          <Icon name="panel-left" size={16} />
        </button>
      {/if}
    </div>

    {#each links as link (link.href)}
      <a
        class="nav"
        href={link.href}
        aria-current={link.current ? "page" : undefined}
        onclick={(e) => follow(e, link.href)}
      >
        <Icon name={link.icon} size={16} /> {link.label}
      </a>
    {/each}

    {#if bots.length}
      <h2 class="label" id="bots-label">
        <a
          href="/bots"
          aria-current={page === "bots" && rows.length === bots.length
            ? "page"
            : undefined}
          onclick={(e) => follow(e, "/bots")}
        >
          Bots
        </a>
      </h2>
      <ul class="chats bots" aria-labelledby="bots-label">
        {#each rows as chat (chat.id)}
          {@const open =
            chat.id === current && (page === "chat" || page === "bot")}
          {@const restart = storyPath(chat.id)}
          {@const place = pinned.indexOf(chat.id)}
          <!-- A bot pinned in the log moves: one whose pin waits for its home
               isn't in the order yet, which would undo the move. -->
          {@const moves = place >= 0 && !chat.bot.pending}
          <!-- A pinned bot drags to another pinned bot's place. -->
          <li
            class={["chat", open && "current", dragged === chat.id && "dragged"]}
            draggable={moves && renaming !== chat.id}
            ondragstart={(e) => ondragstart(e, chat.id, moves)}
            ondragover={(e) => ondragover(e, moves)}
            ondrop={(e) => ondrop(e, chat.id, moves)}
            ondragend={() => (dragged = null)}
          >
            {#if renaming === chat.id}
              <RenameField {chat} ondone={() => renamed(chat.id)} />
            {:else}
              <a
                href={restart ?? chatPath(chat.id)}
                data-chat={chat.id}
                aria-current={open ? "page" : undefined}
                title={restart ? "Play from the start" : undefined}
                onclick={restart ? undefined : (e) => follow(e, chatPath(chat.id))}
              >
                <BotGhost color={chat.bot.color} shape={chat.bot.shape} size={18} />
                <span class="title">{chat.title}</span>
                {@render restartHint(restart)}
                {@render markers(chat)}
                {#if place >= 0}
                  <span class="marker pin" title="Pinned">
                    <Icon name="pin" size={14} />
                    <span class="sr-only">(pinned)</span>
                  </span>
                {/if}
              </a>
              <Menu label="More for {chat.title}">
                <button
                  type="button"
                  role="menuitem"
                  onclick={() => go(botPath(chat.id))}
                >
                  <Icon name="settings" size={16} /> Bot settings
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onclick={() => pin(chat.id, place < 0)}
                >
                  <Icon name="pin" size={16} />
                  {place < 0 ? "Pin to top" : "Unpin"}
                </button>
                {#if moves && place > 0}
                  <button
                    type="button"
                    role="menuitem"
                    onclick={() => reorder(chat.id, place - 1)}
                  >
                    <Icon name="arrow-up" size={16} /> Move up
                  </button>
                {/if}
                {#if moves && place < pinned.length - 1}
                  <button
                    type="button"
                    role="menuitem"
                    onclick={() => reorder(chat.id, place + 1)}
                  >
                    <Icon name="arrow-down" size={16} /> Move down
                  </button>
                {/if}
                <button
                  type="button"
                  role="menuitem"
                  onclick={() => (renaming = chat.id)}
                >
                  <Icon name="pencil" size={16} /> Rename
                </button>
                {#if chat.held}
                  <button
                    type="button"
                    role="menuitem"
                    onclick={() => exportChat(chat.id)}
                  >
                    <Icon name="download" size={16} /> Export
                  </button>
                {/if}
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
          </li>
        {/each}
        {#if rows.length < bots.length}
          <li class={["chat", "all", page === "bots" && "current"]}>
            <a
              href="/bots"
              aria-current={page === "bots" ? "page" : undefined}
              onclick={(e) => follow(e, "/bots")}
            >
              All {bots.length} bots
            </a>
          </li>
        {/if}
      </ul>
    {/if}

    <h2 class="label" id="chats-label">Chats</h2>
    <ChatSearch current={page === "chat" ? current : null} {onnavigate} />
    <!-- While the search has words, the chats it found show in its place. -->
    {#if views.search.kind === "off"}
      {@const chatOpen = newOpen && !newBot.bot}
      <!-- Over the list, not in it, so that it stays as the list scrolls. -->
      <div class="new">
        <div class={["chat", chatOpen && "current"]}>
          <a
            href="/"
            aria-current={chatOpen ? "page" : undefined}
            onclick={newChat}
          >
            <Icon name="plus" size={16} /> New chat
          </a>
          {#if offersIncognito}
            <Menu label="More ways to start a chat">
              {#snippet trigger()}<Icon name="chevron-down" size={16} />{/snippet}
              <button type="button" role="menuitem" onclick={newIncognito}>
                <Icon name="mask" size={16} /> New incognito chat
              </button>
            </Menu>
          {/if}
        </div>
        {#if views.bots}
          {@const botOpen = newOpen && !!newBot.bot}
          <div class={["chat", botOpen && "current"]}>
            <button
              type="button"
              aria-current={botOpen ? "page" : undefined}
              onclick={() => startBot(onnavigate)}
            >
              <Icon name="bot" size={16} /> New bot
            </button>
          </div>
        {/if}
      </div>
      {#if chats.length}
        <ul class="chats" aria-labelledby="chats-label">
          {#each chats as chat (chat.id)}
            {@const open = chat.id === current && page === "chat"}
            {@const restart = storyPath(chat.id)}
            <li class={["chat", open && "current"]}>
              {#if chat.incognito}
                <button
                  type="button"
                  class="row"
                  aria-current={open ? "page" : undefined}
                  onclick={() => showIncognito(chat.id)}
                >
                  <span class="marker" role="img" aria-label="Incognito chat">
                    <Icon name="mask" size={16} />
                  </span>
                  <span class="title">{chat.title}</span>
                  {@render markers(chat)}
                </button>
                <Menu label="More for {chat.title}">
                  <button
                    type="button"
                    role="menuitem"
                    class="danger"
                    onclick={() => endIncognito(chat.id)}
                  >
                    <Icon name="x" size={16} /> End incognito chat
                  </button>
                </Menu>
              {:else if renaming === chat.id}
                <RenameField {chat} ondone={() => renamed(chat.id)} />
              {:else}
                <a
                  href={restart ?? chatPath(chat.id)}
                  data-chat={chat.id}
                  aria-current={open ? "page" : undefined}
                  title={restart ? "Play from the start" : undefined}
                  onclick={restart ? undefined : (e) => follow(e, chatPath(chat.id))}
                >
                  <span class="title">{chat.title}</span>
                  {@render restartHint(restart)}
                  {@render markers(chat)}
                </a>
                <Menu label="More for {chat.title}">
                  <button
                    type="button"
                    role="menuitem"
                    onclick={() => (renaming = chat.id)}
                  >
                    <Icon name="pencil" size={16} /> Rename
                  </button>
                  {#if views.bots}
                    <button
                      type="button"
                      role="menuitem"
                      onclick={() => makeBotOf(chat)}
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
                  {#if account.sends_feedback}
                    <button
                      type="button"
                      role="menuitem"
                      onclick={() => shareFeedback(chat)}
                    >
                      <Icon name="send" size={16} />
                      {FEEDBACK.action}
                    </button>
                  {/if}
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
            </li>
          {/each}
        </ul>
      {/if}
      <!-- A first sync lists only the chats made here until it ends. -->
      {#if account.sync.first_sync}
        <p class="none">Loading chats…</p>
      {:else if !chats.length}
        <p class="none">Your chats will show here.</p>
      {/if}
    {/if}

    <h2 class="label" id="homes-label">Homes</h2>
    <ul class="homes" aria-labelledby="homes-label">
      {#each views.homes as home (home.id)}
        {#if onclose}
          {@const asks = homeAsks(home, views.credits)}
          <li class="home line">
            <a
              class="button home-row"
              href={settingsDestination("homes", homeTitle(home))}
              onclick={(e) => showHome(e, homeTitle(home))}
            >
              <Icon name={homeIcon(home)} size={18} />
              <span class="home-text">
                <span class="home-name">{home.name}</span>
                {#if asks}
                  <span class={["pill", asks.tone]}>{asks.label}</span>
                {/if}
              </span>
            </a>
            {#if home.kind === "cloud"}
              <button
                type="button"
                class="ghost icon sm"
                aria-label="Desktop"
                title="Desktop"
                onclick={(e) => void openDesktopView(home.id, e.currentTarget)}
              >
                <Icon name="monitor" size={16} />
              </button>
            {/if}
          </li>
        {:else}
          {@const status = sidebarStatus(home, views.credits)}
          {@const failed = hostFailed(views.settings, home)}
          <li
            class={["home", home.selected && "selected"]}
            data-home={home.id}
          >
            <button
              type="button"
              class={["home-row", home.selected && "selected"]}
              aria-pressed={home.selected}
              title={home.selected ? "New chats go here" : "Send new chats here"}
              onclick={() => dispatch({ kind: "select_home", home: home.id })}
            >
              <Icon name={homeIcon(home)} size={18} />
              <span class="home-text">
                <span class="home-name">{home.name}</span>
                {#if status.detail}
                  <span class="home-detail">{status.detail}</span>
                {/if}
              </span>
              <span class={["pill", status.tone]}>{status.label}</span>
            </button>
            {#if status.progress !== undefined}
              {@const progress = status.progress}
              <div
                class={["wake", progress === null && "unknown"]}
                role="progressbar"
                aria-label="Waking {home.name}"
                aria-valuemin={0}
                aria-valuemax={1}
                aria-valuenow={progress ?? undefined}
              >
                {#if progress !== null}
                  <span style:width="{progress * 100}%"></span>
                {/if}
              </div>
            {/if}
            <!-- While the home wakes, its row says the wake's step instead. -->
            {#if failed && home.state.kind !== "waking"}
              <div class="under check">
                <HostFailedLine {onnavigate} />
              </div>
            {/if}
            {#if status.action || home.kind === "cloud"}
              <div class="under actions">
                {#if status.action?.kind === "wake"}
                  <button
                    type="button"
                    class="ghost sm action"
                    onclick={(e) => wake(home, e.currentTarget)}
                  >
                    {status.action.label}
                  </button>
                {:else if status.action?.kind === "credits"}
                  <a
                    class="action"
                    href="/credits"
                    onclick={(e) => follow(e, "/credits")}
                  >
                    See your credit
                  </a>
                {/if}
                {#if home.kind === "cloud"}
                  <button
                    type="button"
                    class="ghost sm desktop"
                    onclick={(e) =>
                      void openDesktopView(home.id, e.currentTarget)}
                  >
                    <Icon name="monitor" size={14} /> Desktop
                  </button>
                {/if}
              </div>
            {:else if pairShown(home, pairing === home.id)}
              <div class="under pair"><PairForm {home} /></div>
            {:else if home.state.kind === "unpaired"}
              <div class="under">
                <button
                  type="button"
                  class="ghost sm action"
                  onclick={() => (pairing = home.id)}
                >
                  Pair this device
                </button>
              </div>
            {/if}
            {#if home.state.kind === "halted"}
              <div class="under notice">
                <HaltNotice home={home.id} halt={home.state.halt} compact />
              </div>
            {:else if home.disk?.warning}
              <div class="under notice">
                <a
                  class="callout warn disk"
                  href={settingsDestination("homes", diskRow(home))}
                  onclick={(e) => showHome(e, diskRow(home))}
                >
                  {home.disk.warning.title}
                </a>
              </div>
            {/if}
            {#if home.update}
              <div class="under notice">
                <UpdateNotice home={home.id} update={home.update} compact />
              </div>
            {/if}
          </li>
        {/if}
      {/each}
    </ul>

    <div class="foot">
      <ClientBadge />
      {#if sync.kind === "connecting"}
        <p class="sync"><span class="dot connecting"></span> {syncLabel}</p>
      {:else if sync.kind === "offline"}
        <div title={sync.error.message}>
          <p class="sync"><span class="dot offline"></span> {syncLabel}</p>
          <p class="sync-words">{sync.error.message}</p>
        </div>
      {/if}
      {#if views.credits}
        <a
          class="nav credits"
          href="/credits"
          aria-current={page === "credits" ? "page" : undefined}
          onclick={(e) => follow(e, "/credits")}
        >
          <Icon name="coins" size={16} />
          Credits
        </a>
      {/if}
      {#if account.sends_feedback}
        <button
          type="button"
          class="ghost feedback"
          onclick={() => shareFeedback(openChat)}
        >
          {FEEDBACK.action}
        </button>
      {/if}
      {@render accountMenu(false)}
    </div>
  </div>
</nav>

<style>
  .settings-dot {
    display: inline-block;
    width: 0.45rem;
    height: 0.45rem;
    margin-inline-start: var(--space-1);
    border-radius: 50%;
    background: var(--warn-text);
    vertical-align: middle;
  }

  .sidebar {
    /* Its width while open, within the page's divider. */
    --w-open: calc(var(--w-sidebar) - 1px);
    position: relative;
    height: 100%;
    min-height: 0;
    background-color: var(--bg-sidebar);
  }

  /* The page's glow, from the middle of the right edge nearly to the left one.
     Halfway it still has three quarters of its strength, so that it lights the
     sidebar evenly rather than in a patch. The strip draws it at the open
     sidebar's size too, and so shows the slice of it along the right edge. */
  .glowing {
    background-image: radial-gradient(
      ellipse 96% 59% at 100% 46%,
      var(--sidebar-glow) 0%,
      color-mix(in srgb, var(--sidebar-glow) 99%, transparent) 10%,
      color-mix(in srgb, var(--sidebar-glow) 96.1%, transparent) 20%,
      color-mix(in srgb, var(--sidebar-glow) 91.2%, transparent) 30%,
      color-mix(in srgb, var(--sidebar-glow) 84.4%, transparent) 40%,
      color-mix(in srgb, var(--sidebar-glow) 75.8%, transparent) 50%,
      color-mix(in srgb, var(--sidebar-glow) 65.4%, transparent) 60%,
      color-mix(in srgb, var(--sidebar-glow) 53.2%, transparent) 70%,
      color-mix(in srgb, var(--sidebar-glow) 39.1%, transparent) 80%,
      color-mix(in srgb, var(--sidebar-glow) 22.7%, transparent) 90%,
      transparent 100%
    );
    background-position: right;
    background-repeat: no-repeat;
    background-size: var(--w-open) 100%;
  }

  /* On paper it would show as rings. */
  @media print {
    .glowing {
      background-image: none;
    }
  }

  .open {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    padding: var(--space-3) var(--space-3) var(--space-2);
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  /* Out of sight at its own size, so that its lists keep their scroll and its
     words their lines. */
  .open[inert] {
    position: absolute;
    top: 0;
    left: 0;
    width: var(--w-open);
    visibility: hidden;
  }

  .head {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    height: 2.5rem;
    padding: 0 var(--space-2);
  }

  .head:has(:global(.deployment-tag)) {
    container-type: inline-size;
  }

  /* As the tabs button, its edge in line with the rows' under it. */
  .sidebar-toggle {
    flex: none;
    width: 2rem;
    margin-right: calc(-1 * var(--space-2));
    padding: 0;
  }

  /* Leave a quarter of the header for Close. */
  .head .wordmark {
    --wordmark-width: 75cqi;
  }

  /* Staging's release adds a line under the name, which stays in place. */
  .head:has(:global(.release)) {
    align-items: flex-start;
    height: auto;
    padding-bottom: var(--space-1);
  }

  .head .wordmark:has(:global(.release)) {
    margin-top: 0.3125rem;
  }

  .nav {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    height: 2.25rem;
    margin-top: var(--space-1);
    padding: 0 var(--space-3);
    border-radius: var(--radius);
    color: var(--text);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
    text-decoration: none;
  }

  .nav:hover,
  .nav[aria-current="page"] {
    background: var(--surface-2);
    color: var(--text-strong);
  }

  .label {
    margin: var(--space-5) 0 var(--space-1);
    padding: 0 var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-strong);
    letter-spacing: 0;
  }

  /* With the foot, at the bottom, however few chats there are. */
  #homes-label {
    margin-top: auto;
    padding-top: var(--space-5);
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .chats {
    flex: 1 1 auto;
    min-height: 6rem;
    overflow-y: auto;
  }

  /* Over the chats, which scroll under them. */
  .bots {
    flex: none;
    min-height: 0;
    overflow-y: visible;
  }

  .label a {
    color: inherit;
    text-decoration: none;
  }

  .label a:hover,
  .label a[aria-current="page"] {
    color: var(--text-strong);
  }

  .chat.dragged {
    opacity: 0.5;
  }

  /* Under the bots' names, past their ghosts. */
  .all a {
    padding-left: calc(var(--space-2) + 18px + var(--space-2));
    color: var(--text-muted);
  }

  .chat {
    position: relative;
    border-radius: var(--radius);
  }

  .new {
    display: flex;
    flex: none;
    gap: var(--space-1);
  }

  .new .chat {
    flex: 1;
  }

  .chat:hover,
  .chat.current {
    background: var(--surface-2);
  }

  .chat.current {
    background: var(--surface-3);
  }

  .chat a,
  .row,
  .new .chat > button {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    height: 2.25rem;
    padding: 0 var(--space-2);
    border-radius: inherit;
    color: var(--text);
    font-size: var(--fs-sm);
    text-decoration: none;
  }

  .chat a:focus-visible,
  .row:focus-visible {
    outline-offset: -2px;
  }

  /* Their icons under the search's. Their words stay on one line, where the
     current one's heavier type would otherwise wrap in half the row. */
  .new a,
  .new .chat > button {
    padding: 0 var(--space-3);
    white-space: nowrap;
  }

  .new .chat > button,
  .row {
    width: 100%;
    background: transparent;
    font-weight: inherit;
  }

  .row {
    border: 0;
    line-height: inherit;
    text-align: left;
  }

  .new .current > button,
  .chat.current .row,
  .chat.current a {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .marker {
    display: inline-flex;
    flex: none;
    color: var(--text-muted);
  }

  .marker.restart {
    gap: var(--space-1);
    align-items: center;
    font-size: var(--fs-xs);
  }

  .marker.running {
    color: var(--accent);
  }

  /* The pin, in a column of its own, after the dot for news. */
  .marker.pin {
    justify-content: center;
    width: 14px;
  }

  /* Waiting for the user: the dot, in the spinner's place. A reply the user
   * hasn't seen: the accent's dot, before any other marker. */
  .marker:is(.you, .new) {
    align-items: center;
    justify-content: center;
    width: 14px;
  }

  /* The ⋯, over the title's end: on hover or focus, and always on the open
   * chat and on touch. */
  .chat :global(.menu-root) {
    position: absolute;
    top: 0;
    right: 0;
    opacity: 0;
  }

  .chat :global(.menu-root .trigger) {
    width: 2.25rem;
    height: 2.25rem;
  }

  .chat:is(:hover, :focus-within, .current) :global(.menu-root) {
    opacity: 1;
  }

  .chat:is(:hover, :focus-within, .current) :is(a, .row) {
    padding-right: 2.5rem;
  }

  /* New chat's other ways always show, beside its words. */
  .new .chat :global(.menu-root) {
    opacity: 1;
  }

  .new .chat :global(.menu-root .trigger) {
    width: 1.75rem;
  }

  .new .chat:has(:global(.menu-root)) a {
    padding-right: 1.75rem;
  }

  .none {
    padding: var(--space-1) var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .homes {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  /* A home with all its lines, which the selected one's box holds. */
  .home {
    border: 1px solid transparent;
    border-radius: var(--radius);
  }

  .home:has(.under) {
    padding-bottom: var(--space-1);
  }

  .home.line {
    display: flex;
    gap: var(--space-1);
    align-items: center;
  }

  .home.selected {
    border-color: var(--border);
    background: var(--surface);
  }

  .home-row {
    position: relative;
    gap: var(--space-3);
    justify-content: flex-start;
    width: 100%;
    height: auto;
    min-height: 2.75rem;
    padding: var(--space-2);
    border: 0;
    border-radius: calc(var(--radius) - 1px);
    background: none;
    color: var(--text-2);
    font-weight: var(--fw-label);
    text-align: left;
    white-space: normal;
  }

  .home-row:hover {
    background: var(--surface-2);
  }

  .home-row.selected {
    background: none;
    color: var(--text-strong);
  }

  /* The tree's trunk, from under the home's icon to its first line. */
  .home:has(.under) .home-row::after {
    position: absolute;
    top: calc(50% + 9px + var(--space-1));
    bottom: 0;
    left: calc(var(--space-2) + 9px);
    border-left: 1px solid var(--border-strong);
    content: "";
  }

  .home-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .home-name {
    font-size: var(--fs-sm);
  }

  /* In the drawer, what the home asks for goes under its name where the two
     don't fit on one line. */
  .line .home-text {
    flex-flow: row wrap;
    gap: 2px var(--space-3);
    align-items: center;
  }

  .line .home-name {
    flex: 1 1 auto;
  }

  /* Words too long for the row go on another line, and leave the button
     beside them its place. */
  .line .pill {
    height: auto;
    min-height: 1.375rem;
    border-radius: 0.6875rem;
    line-height: 1.3;
    white-space: normal;
  }

  .home-detail {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 400;
    line-height: 1.35;
  }

  .wake {
    height: 3px;
    margin: 0 var(--space-2) var(--space-1)
      calc(var(--space-2) + 18px + var(--space-3));
    overflow: hidden;
    border-radius: 2px;
    background: var(--border);
  }

  .wake span {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
    transition: width var(--dur) var(--ease);
  }

  /* How far the wake is isn't known, so light moves along the bar, as along
     text under way. */
  .wake.unknown {
    background:
      linear-gradient(90deg, var(--border), var(--accent), var(--border))
      0 0 / 200% 100%;
    animation: shimmer 1.6s linear infinite;
  }

  /* One of a home's lines, under its name. `--mid` is how far down the
     tree's branch meets it. */
  .under {
    --mid: 0.875rem;
    --trunk: calc(-9px - var(--space-3));
    position: relative;
    min-height: 1.75rem;
    margin-left: calc(var(--space-2) + 18px + var(--space-3));
  }

  .check {
    display: flex;
    align-items: center;
  }

  .pair,
  .notice {
    margin-right: var(--space-2);
    padding: var(--space-1) 0;
  }

  .notice {
    --mid: 1.25rem;
  }

  /* The trunk past a line that isn't the last, and the branch to it. */
  .under:not(:last-child)::after {
    position: absolute;
    inset: 0 auto 0 var(--trunk);
    border-left: 1px solid var(--border-strong);
    content: "";
  }

  .under::before {
    position: absolute;
    top: var(--mid);
    left: calc(var(--trunk) + 1px);
    width: calc(8px + var(--space-3) - var(--space-2));
    border-top: 1px solid var(--border-strong);
    content: "";
  }

  /* The last one's branch is the trunk's end, turned to it. */
  .under:last-child::before {
    top: 0;
    left: var(--trunk);
    width: calc(9px + var(--space-3) - var(--space-2));
    height: calc(var(--mid) + 1px);
    border: solid var(--border-strong);
    border-width: 0 0 1px 1px;
    border-bottom-left-radius: var(--space-2);
  }

  /* A wake's bar stands between the trunk's parts, so it goes on past it. */
  .wake + .under::after,
  .wake + .under:last-child::before {
    margin-top: calc(-3px - var(--space-1));
  }

  .wake + .under:last-child::before {
    height: calc(var(--mid) + 4px + var(--space-1));
  }

  /* As a halted home's notice, in a warning's tone. */
  .disk {
    padding: var(--space-2);
    color: var(--text-strong);
    font-size: var(--fs-xs);
    line-height: 1.35;
    text-decoration: none;
  }

  .disk:hover {
    text-decoration: underline;
  }

  /* The row's action, then a cloud home's "Desktop", on one line. */
  .actions {
    display: flex;
    flex-wrap: wrap;
  }

  button.action,
  a.action,
  .desktop {
    height: 1.75rem;
    padding: 0 var(--space-2);
  }

  /* So that its words, not its box, stand under the home's name. */
  .under > a.action {
    margin-left: calc(-1 * var(--space-2));
  }

  /* Past its border too. */
  .under > button:first-child {
    margin-left: calc(-1px - var(--space-2));
  }

  button.action,
  a.action {
    color: var(--accent);
  }

  .desktop {
    color: var(--text-muted);
  }

  /* As the ghost button beside it. */
  a.action {
    display: inline-flex;
    align-items: center;
    font-size: var(--fs-xs);
    font-weight: var(--fw-strong);
    text-decoration: none;
  }

  .foot {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-top: var(--space-4);
  }

  .sync {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    padding: 0 var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  /* Under the state, indented past its dot: one line cut to fit, whole in
   * the tooltip. Without hover there is no tooltip, so it wraps instead. */
  .sync-words {
    padding: 0 var(--space-2) 0 calc(var(--space-2) * 2 + 7px);
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @media (hover: none) {
    .sync-words {
      white-space: normal;
    }
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warn-text);
  }

  .dot.connecting {
    background: var(--text-muted);
    animation: fade-in 1s ease-in-out infinite alternate;
  }

  /* A reply the user hasn't seen. */
  .marker.new .dot {
    background: var(--accent);
  }

  .credits {
    margin: 0;
  }

  .feedback {
    justify-content: flex-start;
    height: 2rem;
    padding: 0 var(--space-3);
    border-radius: var(--radius);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  .foot :global(.account) {
    gap: var(--space-3);
    justify-content: flex-start;
    width: 100%;
    height: 3rem;
    padding: 0 var(--space-2);
    border-radius: var(--radius);
    text-align: left;
  }

  .foot :global(.account.current) {
    background: var(--surface-3);
  }

  .foot :global(.items) {
    top: auto;
    bottom: calc(100% + var(--space-1));
    left: 0;
    right: auto;
  }

  .avatar {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 2rem;
    height: 2rem;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent);
  }

  /* At the button's corner, cut out of the icon by a ring of the strip's
     colour. */
  .account-mark {
    position: absolute;
    top: 1px;
    right: 1px;
    box-shadow: 0 0 0 2px var(--bg-sidebar);
  }

  .account-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    font-size: var(--fs-xs);
  }

  .account-label {
    color: var(--text-strong);
    font-size: var(--fs-sm);
  }

  .account-text .mono {
    color: var(--text-muted);
    font-weight: 400;
  }

  @media (hover: none) {
    .chat :global(.menu-root) {
      opacity: 1;
    }

    .chat :is(a, .row) {
      padding-right: 2.5rem;
    }
  }

  @media (max-width: 879px) {
    /* On a short phone the homes give way, and scroll. */
    .nav {
      flex: none;
    }

    .chat :is(a, .row),
    .chat :global(.menu-root .trigger) {
      height: 2.75rem;
    }
  }
</style>
