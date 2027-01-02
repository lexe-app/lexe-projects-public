<script lang="ts">
import { onMount, tick, untrack } from "svelte";
import { MediaQuery } from "svelte/reactivity";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import BotPage from "../bots/BotPage.svelte";
import BotsPage from "../bots/BotsPage.svelte";
import ChatPage from "../chat/ChatPage.svelte";
import CreditsPage from "../credits/CreditsPage.svelte";
import { followCredits } from "../credits/places.svelte";
import { checksOnReturn } from "../credits/stripe";
import FilesPage from "../files/FilesPage.svelte";
import { demoBuild } from "../lib/demo";
import { device } from "../lib/device.svelte";
import { navigate, type Route } from "../lib/router.svelte";
import { dispatch, onChatGone, views } from "../lib/views.svelte";
import RoutinesPage from "../routines/RoutinesPage.svelte";
import CloudKey from "../settings/CloudKey.svelte";
import DebugPage from "../settings/DebugPage.svelte";
import DeleteAccount from "../settings/DeleteAccount.svelte";
import { settingsBack } from "../settings/places";
import SettingsBack from "../settings/SettingsBack.svelte";
import SettingsWindow from "../settings/SettingsWindow.svelte";
import Icon from "../ui/Icon.svelte";
import AddComputer from "./AddComputer.svelte";
import DemoBar from "./DemoBar.svelte";
import Sidebar from "./Sidebar.svelte";
import SidePane from "./SidePane.svelte";
import SyncBanner from "./SyncBanner.svelte";
import { panelWidth } from "./tabs.svelte";

/**
 * The signed-in app: the sidebar beside the page the route names, open or
 * collapsed to a strip. On a phone-sized screen the sidebar is a drawer,
 * opened from the page's header.
 */
let { route, account }: { route: Route; account: AccountView } = $props();

const backToSettings = $derived(settingsBack());
const settingsWindow = $derived(
  route.page === "settings" ||
    (backToSettings !== null &&
      ["add", "credits", "bots", "routines", "debug"].includes(route.page)),
);
const narrow = new MediaQuery("max-width: 879px");
/** Whether the sidebar is collapsed to its strip, as the drawer never is. */
const collapsed = $derived(
  device.sidebarCollapsed && !narrow.current && !settingsWindow,
);
let drawerOpen = $state(false);
/**
 * Whether the account's deletion screen shows. It lives here rather than in
 * Settings, so a change of page can't close it while it works.
 */
let deleting = $state(false);
let toggle = $state<HTMLButtonElement>();
let drawer = $state<HTMLElement>();
let side = $state<HTMLElement>();

/** The page showing: the bots' pages only where the client shows bots. */
const page = $derived(
  route.page === "chat" ||
    route.page === "settings" ||
    route.page === "routines" ||
    (views.bots && (route.page === "bots" || route.page === "bot")) ||
    route.page === "files" ||
    route.page === "credits"
    ? route.page
    : "other",
);

async function openDrawer() {
  drawerOpen = true;
  await tick();
  drawer?.querySelector<HTMLElement>("button, a")?.focus();
}

/** An incognito chat ended, other than with the account's session. */
let ended = $state(false);
onMount(() =>
  onChatGone((chat) => {
    const gone = views.chats.find(({ id }) => id === chat);
    if (gone?.incognito && views.session?.kind === "ready") ended = true;
  }),
);

/** Shows the list of chats, in the drawer on a phone, and focuses "New chat". */
async function showList() {
  if (narrow.current) drawerOpen = true;
  await tick();
  const links = (drawer ?? side)?.querySelectorAll<HTMLElement>('a[href="/"]');
  // The wordmark leads there too, first, and the strip's link is an icon.
  [...(links ?? [])].findLast((link) => !link.closest("[inert]"))?.focus();
}

/** Closes the drawer, and focuses its button once the page isn't inert. */
async function closeDrawer({ refocus = true } = {}) {
  drawerOpen = false;
  await tick();
  if (refocus) toggle?.focus();
}

// A wide screen has no drawer.
$effect(() => {
  if (!narrow.current) drawerOpen = false;
});

// A new page closes the drawer, as one a link in a desktop's view opens from
// over it.
$effect(() => {
  void route;
  if (untrack(() => drawerOpen)) closeDrawer({ refocus: false });
});

// An end returns to the list, after the change of page closes the drawer above.
$effect(() => {
  if (!ended) return;
  ended = false;
  showList();
});

// The Routines page's address, which people kept, goes to the Bots page,
// which lists the routines where the client shows bots.
$effect(() => {
  if (route.page === "routines" && views.bots) {
    navigate("/bots", { replace: true });
  }
});

// What a payment, a change or a wallet's flow came to is followed on any
// page.
$effect(() => {
  const credits = views.credits;
  untrack(() => followCredits(credits));
});

/**
 * Coming back, as from Stripe's page or a wallet, checks what may have
 * changed meanwhile.
 */
function back() {
  if (views.credits && checksOnReturn(views.credits)) {
    dispatch({ kind: "check_payment" });
  }
}
</script>

<svelte:window
  onfocus={back}
  onkeydown={(e) => {
    if (e.key !== "Escape" || !drawerOpen) return;
    // A dialog over the drawer, such as a desktop's view, takes its Escape.
    if (document.querySelector("dialog[open]")) return;
    // Taken, so that the page under the drawer doesn't act on it too.
    e.preventDefault();
    closeDrawer();
  }}
/>

{#snippet menuButton()}
  {#if settingsWindow && backToSettings}
    <SettingsBack href={backToSettings} />
  {:else if narrow.current && !settingsWindow}
    <button
      type="button"
      class="ghost icon"
      aria-label="Chats and homes"
      aria-expanded={drawerOpen}
      bind:this={toggle}
      onclick={openDrawer}
    >
      <Icon name="menu" size={20} />
    </button>
  {/if}
{/snippet}

{#snippet cloudKey()}
  <CloudKey />
{/snippet}

<a class="skip-link" href="#main">Skip to content</a>
{#if demoBuild}<DemoBar />{/if}
<div
  class={["main", narrow.current && "narrow", collapsed && "collapsed", demoBuild && "demo", settingsWindow && "settings-window"]}
  style:--w-panel={panelWidth.current === null
    ? null
    : `${panelWidth.current}px`}
>
  {#snippet sidebar(onclose?: () => void)}
    <Sidebar
      {account}
      current={route.page === "bot"
        ? route.chat
        : (views.chat?.id ?? (route.page === "chat" ? route.chat : null))}
      {page}
      {collapsed}
      onnavigate={() => drawerOpen && closeDrawer({ refocus: false })}
      {onclose}
    />
  {/snippet}
  {#if !settingsWindow && !narrow.current}
    <div class="side" bind:this={side}>{@render sidebar()}</div>
  {:else if !settingsWindow && drawerOpen}
    <div
      class="side drawer"
      bind:this={drawer}
      role="dialog"
      aria-modal={!demoBuild}
      aria-label="Chats and homes"
    >
      {@render sidebar(() => closeDrawer())}
    </div>
    <button
      type="button"
      class="scrim"
      aria-label="Close"
      tabindex="-1"
      onclick={() => closeDrawer()}
    ></button>
  {/if}
  <main class="content" id="main" inert={drawerOpen}>
    {#if account.sync.state.kind === "refused"}
      <SyncBanner state={account.sync.state} email={account.email} />
    {/if}
    <div class="page">
      {#if route.page === "settings"}
        <SettingsWindow
          section={route.section}
          {account}
          ondelete={() => (deleting = true)}
        />
      {:else if route.page === "routines" && !views.bots}
        <RoutinesPage {menuButton} {cloudKey} />
      {:else if views.bots && (route.page === "bots" || route.page === "routines")}
        <BotsPage {menuButton} {cloudKey} />
      {:else if views.bots && route.page === "bot"}
        <!-- Anew for each bot, so that a form open on one closes. -->
        {#key route.chat}
          <BotPage chat={route.chat} {menuButton} />
        {/key}
      {:else if route.page === "files"}
        <FilesPage {route} {menuButton} />
      {:else if route.page === "credits"}
        <CreditsPage {menuButton} />
      {:else if route.page === "chat"}
        <ChatPage routed={route.chat} {menuButton} />
      {:else if route.page === "add"}
        <AddComputer {account} {menuButton} />
      {:else if route.page === "debug"}
        <DebugPage {menuButton} />
      {:else}
        <div class="not-found">
          <h1>Nothing here</h1>
          <p class="muted">This page doesn't exist.</p>
          <button type="button" onclick={() => navigate("/")}>
            Start a new chat
          </button>
        </div>
      {/if}
    </div>
  </main>
  <SidePane />
</div>

{#if deleting}
  <DeleteAccount {account} onclose={() => (deleting = false)} />
{/if}

<style>
  .main {
    /* The sidebar's column. */
    --w-side: var(--w-sidebar);
    display: grid;
    grid-template-columns: var(--w-side) 1fr;
    height: 100%;
    min-height: 0;
  }

  /* The strip's buttons, its padding and the divider. */
  .main.collapsed {
    --w-side: calc(3.25rem + 1px);
  }

  .main.demo {
    position: relative;
    flex: 1;
    height: auto;
  }

  /* The panel beside the chat: its share of the room, else the width its
     handle sets, as far as the chat keeps CHAT_MIN (360px). */
  .main:not(.settings-window):has(> :global(.page-dialog.pane)) {
    grid-template-columns:
      var(--w-side) minmax(360px, 2fr)
      minmax(0, var(--w-panel, 3fr));
    grid-template-rows: minmax(0, 1fr);
  }

  .main.narrow,
  .main.settings-window {
    grid-template-columns: 1fr;
  }

  .side {
    min-height: 0;
    border-right: 1px solid var(--border);
  }

  /* The divider, faintest beside the middle of the sidebar's glow. It eases
   * there along a cosine that starts above the window and ends below it, as
   * the glow is nearly as tall as the sidebar. */
  .side:not(.drawer) {
    border-image: linear-gradient(
        color-mix(in srgb, var(--divider-glow) 20.6%, var(--divider)) -6.8%,
        color-mix(in srgb, var(--divider-glow) 34.5%, var(--divider)) 0.8%,
        color-mix(in srgb, var(--divider-glow) 50%, var(--divider)) 8.3%,
        color-mix(in srgb, var(--divider-glow) 65.5%, var(--divider)) 15.8%,
        color-mix(in srgb, var(--divider-glow) 79.4%, var(--divider)) 23.4%,
        color-mix(in srgb, var(--divider-glow) 90.5%, var(--divider)) 30.9%,
        color-mix(in srgb, var(--divider-glow) 97.6%, var(--divider)) 38.5%,
        var(--divider-glow) 46%,
        color-mix(in srgb, var(--divider-glow) 97.6%, var(--divider)) 54.9%,
        color-mix(in srgb, var(--divider-glow) 90.5%, var(--divider)) 63.7%,
        color-mix(in srgb, var(--divider-glow) 79.4%, var(--divider)) 72.5%,
        color-mix(in srgb, var(--divider-glow) 65.5%, var(--divider)) 81.4%,
        color-mix(in srgb, var(--divider-glow) 50%, var(--divider)) 90.2%,
        color-mix(in srgb, var(--divider-glow) 34.5%, var(--divider)) 99.1%,
        color-mix(in srgb, var(--divider-glow) 20.6%, var(--divider)) 107.9%
      )
      0 1 0 0;
  }

  /* The plain border, which high contrast draws in the system's colour. */
  @media print, (forced-colors: active) {
    .side:not(.drawer) {
      border-image: none;
    }
  }

  .drawer {
    position: fixed;
    top: 0;
    bottom: 0;
    left: 0;
    z-index: 30;
    width: min(20rem, 86vw);
    padding-top: env(safe-area-inset-top);
    padding-bottom: env(safe-area-inset-bottom);
    background: var(--bg-sidebar);
    box-shadow: var(--shadow-lg);
    animation: slide-in var(--dur) var(--ease);
  }

  .scrim {
    position: fixed;
    inset: 0;
    z-index: 29;
    width: auto;
    height: auto;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: var(--scrim);
    animation: fade-in var(--dur) var(--ease);
  }

  .scrim:hover {
    background: var(--scrim);
  }

  @keyframes slide-in {
    from {
      transform: translateX(-100%);
    }
  }

  .content {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    padding-top: env(safe-area-inset-top);
  }

  .demo .drawer,
  .demo .scrim {
    position: absolute;
  }

  .demo .content,
  .demo .drawer {
    padding-top: 0;
  }

  .page {
    flex: 1;
    min-height: 0;
  }

  /* Over a small phone's keyboard the banner would leave the page no room, so
     they scroll together. */
  @media (max-height: 25rem) {
    .content:has(> :global(.sync-banner)) {
      overflow-y: auto;
    }

    .content:has(> :global(.sync-banner)) > .page {
      min-height: 100%;
    }
  }

  .not-found {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    align-items: flex-start;
    max-width: 30rem;
    margin: 0 auto;
    padding: var(--space-12) var(--gutter);
  }
</style>
