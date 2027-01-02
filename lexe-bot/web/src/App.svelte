<script lang="ts">
import { onDestroy, onMount } from "svelte";
import type { ErrorView } from "../wasm/lexe_bot_wasm.js";
import { endPictureSession, forgetThumbnails } from "./chat/attached";
import { forgetDraft, forgetDrafts } from "./chat/drafts.svelte";
import { forgetPictures } from "./chat/pictures";
import { closeViewer } from "./chat/viewer.svelte";
import { handBack } from "./credits/walletTab";
import { resetDevice } from "./lib/actions";
import { live, withdrawAll } from "./lib/announce.svelte";
import { clientKind, makeClient, UnknownScenario } from "./lib/client";
import { demoBuild } from "./lib/demo";
import { appName } from "./lib/deployment";
import { LOCAL_TZ } from "./lib/format";
import { TurnNotices } from "./lib/notices.svelte";
import {
  chatPath,
  navigate,
  parseRoute,
  router,
  shownRoute,
} from "./lib/router.svelte";
import {
  connect,
  dispatch,
  onAccountGone,
  onChatGone,
  openRoutedChat,
  views,
} from "./lib/views.svelte";
import {
  addLink,
  followAdding,
  openAddLink,
  takeAddLink,
} from "./main/addLink.svelte";
import Main from "./main/Main.svelte";
import AskReset from "./reset/AskReset.svelte";
import LinkPage from "./reset/LinkPage.svelte";
import CheckoutDone from "./session/CheckoutDone.svelte";
import CodePage from "./session/CodePage.svelte";
import { CodeStep } from "./session/codeStep";
import { GoneNotice } from "./session/gone.svelte";
import Locked from "./session/Locked.svelte";
import Notice from "./session/Notice.svelte";
import Scenarios from "./session/Scenarios.svelte";
import SignedOut from "./session/SignedOut.svelte";
import DeploymentTag from "./ui/DeploymentTag.svelte";
import Ghost from "./ui/Ghost.svelte";
import Spinner from "./ui/Spinner.svelte";
import Toaster from "./ui/Toaster.svelte";
import JoinWaitlist from "./waitlist/JoinWaitlist.svelte";
import WaitlistLink from "./waitlist/WaitlistLink.svelte";

const ELSEWHERE =
  "One tab at a time can have your account. Use your account here, and " +
  "the other tab stops using your account.";
const FAILED =
  "This browser's copy of your account couldn't be read. Reloading tries " +
  "again. Nothing is lost on lexe.bot's server.";
const UNREADABLE =
  "lexe.bot couldn't read what this browser keeps for it. A newer version " +
  "of lexe.bot may have written the data, so reload the page first. If " +
  "reloading doesn't help, you can reset this browser.";
const RESET = { label: "Reset this browser", take: resetDevice };

const route = $derived(shownRoute());
const session = $derived(views.session);
let demoEntry = demoBuild && location.pathname === "/";
let stopDemoUpdates: (() => void) | undefined;
let destroyed = false;
onDestroy(() => {
  destroyed = true;
  stopDemoUpdates?.();
});
/** The open account, once the session is ready. */
const account = $derived(session?.kind === "ready" ? session.account : null);
/** Why the client didn't load: `?fake=<name>` named no scenario, or else. */
let loadError = $state<UnknownScenario | "failed" | null>(null);
/**
 * Back from a wallet's page: the query, which goes to the account once one
 * is ready, unless the tab whose flow opened the page takes it.
 */
let walletReturn = $state(
  parseRoute(location.pathname).page === "wallet_return"
    ? location.search
    : null,
);
/** Back from a wallet's page, the tab whose flow opened it took the query. */
let handedBack = $state(false);
/**
 * Bumped by each new fragment. A link pasted over a mailed link's page
 * changes only the fragment, so nothing reloads, and the page must restart
 * to take the new token.
 */
let fragments = $state(0);

onMount(() => {
  // Back from Stripe, or at a code mail's link, a tab starts no client: the
  // tab that asked has the account.
  if (route.page === "checkout_done" || route.page === "code") return;
  // Back from a wallet's page, the tab whose flow opened it takes the query,
  // if it's open; else this page sends it itself.
  if (walletReturn === null) return load();
  handBack(walletReturn).then((taken) => {
    if (!taken) return load();
    handedBack = true;
    // Where the browser won't let it close itself, the page asks the user to.
    window.close();
  });
});

function load() {
  makeClient().then(
    (client) => {
      if (demoBuild && destroyed) {
        client.free();
        return;
      }
      stopDemoUpdates = connect(client);
      // Each message carries the device's zone, which a page load finds anew.
      dispatch({ kind: "set_time_zone", tz: LOCAL_TZ || null });
    },
    (e) => {
      console.error("The client didn't load", e);
      loadError = e instanceof UnknownScenario ? e : "failed";
    },
  );
}

// Once the account is open, a wallet's return goes to it, then to Credits,
// and the sign-in pages give way to a new chat.
$effect(() => {
  if (!account) return;
  if (walletReturn !== null) {
    dispatch({ kind: "wallet_returned", query: walletReturn });
    walletReturn = null;
    navigate("/credits", { replace: true });
  } else if (["sign_up", "sign_in", "recover"].includes(route.page)) {
    navigate("/", { replace: true });
  }
});

// A computer's link leaves the address at once, and opens once the account
// is open.
$effect(() => {
  if (route.page === "add" && router.hash) takeAddLink();
});
$effect(() => {
  if (account && addLink.secret) openAddLink(addLink.secret);
});
$effect(() => {
  if (account) followAdding(account.attach);
});

// A fresh demo opens the player-selected story as soon as it loads.
$effect(() => {
  if (route.page !== "chat" || route.chat !== null) demoEntry = false;
  if (!account || route.page !== "chat") return;
  if (demoEntry) {
    const playback = views.demoPlayback;
    if (!playback || playback.phase === "loading") return;
    const chat = playback.chats[playback.index];
    demoEntry = false;
    if (chat && playback.phase !== "failed") {
      navigate(chatPath(chat), { replace: true });
      return;
    }
  }
  openRoutedChat(route.chat);
});

/** Whether the tab shows. */
let visible = $state(document.visibilityState === "visible");
/**
 * The chat the user can see: a chat's page, open, in a tab that shows. An
 * incognito chat has no unread mark to clear.
 */
const viewing = $derived(
  account &&
    route.page === "chat" &&
    visible &&
    views.chat?.id === route.chat &&
    !views.chat?.incognito
    ? route.chat
    : null,
);
/** The chat the core was last told the user can see: none, as it starts. */
let told: string | null = null;
// The core reads the replies of the chat the user can see.
$effect(() => {
  if (viewing === told) return;
  told = viewing;
  dispatch({ kind: "viewing", chat: viewing });
});

/** That the account was deleted or reset, here or in another tab. */
const gone = new GoneNotice();
onDestroy(() => gone.close());
$effect(() => gone.follow(session));

const incognito = $derived(views.chats.filter((chat) => chat.incognito));
/** Ends the incognito chats, whose end forgets what the page keeps of them. */
function endIncognito() {
  for (const { id } of incognito) dispatch({ kind: "end_incognito", chat: id });
}

/** A turn's end or ask, while the page goes unseen: an incognito chat's none. */
const notices = new TurnNotices();
onDestroy(() => notices.close());
const noticed = $derived(
  incognito.length
    ? views.chats.filter((chat) => !chat.incognito)
    : views.chats,
);
$effect(() => {
  const live = account?.sync.state.kind === "live";
  notices.follow(noticed, views.blocks, live);
});

// What the page keeps of a chat goes with it, deleted here or elsewhere: its
// draft and notification, and the pictures and words kept of any chat, which
// may be its. Math's module, loaded once a formula shows, forgets its own.
onDestroy(
  onChatGone((chat) => {
    forgetDraft(chat);
    notices.forget(chat);
    forgetPictures();
    forgetThumbnails();
    withdrawAll();
  }),
);
// All of it goes with the account's session on this device.
onDestroy(
  onAccountGone(() => {
    forgetDrafts();
    notices.forgetAll();
    forgetPictures();
    closeViewer();
    endPictureSession();
    withdrawAll();
  }),
);

/** A sign-up's or sign-in's code step, kept across a reload of this tab. */
const codeStep = new CodeStep();
$effect(() => codeStep.follow(session));

/** Signing up, in or with the recovery code: the forms show its steps. */
const signingIn = $derived(
  session?.kind === "working" && session.task !== "unlock",
);
/** Another tab has the device's account, or this one is taking it. */
const elsewhere = $derived(
  session?.kind === "open_elsewhere" || session?.kind === "starting",
);
/**
 * Whether the start screen shows: signed out, signing in, awaiting a mailed
 * code or showing a new account's recovery code, or, after a deletion,
 * while another tab has the device's account.
 */
const startScreen = $derived(
  session?.kind === "signed_out" ||
    session?.kind === "awaiting_code" ||
    session?.kind === "recovery_code" ||
    signingIn ||
    (gone.notice !== null && elsewhere),
);
/**
 * This tab had the account, open or locked, since the start screen last
 * showed.
 */
let hadAccount = false;

/**
 * The notice of a reset or password change that this tab last moved to the
 * sign-in page for.
 */
let landed: ErrorView | null = null;

// Once the account is gone, signed out, deleted or reset here or in another
// tab, the start screen shows at its own address, not at a page of the
// account. Signed out, reset or given a new password, the person still
// has the account, so that is the sign-in page, for the new password
// after a reset or a change. A tab opened signed out at such a page keeps
// it, for the account to show once signed in.
$effect(() => {
  if (session?.kind === "ready" || session?.kind === "locked") {
    hadAccount = true;
  }
  if (!startScreen || !(hadAccount || gone.notice !== null)) return;
  hadAccount = false;
  // Without a notice, the tab that had the account signed out.
  if (gone.notice === null) {
    navigate("/sign-in", { replace: true });
    return;
  }
  if (gone.notice.kind !== "account_deleted") {
    if (gone.notice !== landed) navigate("/sign-in", { replace: true });
    landed = gone.notice;
    return;
  }
  const accountPage =
    route.page === "chat"
      ? route.chat !== null
      : ["settings", "routines", "bots", "bot", "files", "credits", "add", "debug"].includes(
          route.page,
        );
  if (accountPage) navigate("/", { replace: true });
});

const signedOutPage = $derived(
  route.page === "sign_in" || route.page === "recover"
    ? route.page
    : route.page === "wallet_return" || route.page === "add"
      ? "sign_in"
      : "sign_up",
);

$effect(() => {
  // The browser keeps the titles of the pages it showed.
  const chat = views.chat?.incognito ? "Incognito chat" : views.chat?.title;
  const title =
    account === null
      ? null
      : route.page === "settings"
        ? "Settings"
        : route.page === "credits"
          ? "Credits"
          : route.page === "add"
          ? "Add a computer"
          : route.page === "debug"
          ? "Debug"
          : route.page === "chat" && chat
          ? chat
          : null;
  const unseen = notices.unseen.size;
  const count = unseen ? `(${unseen}) ` : "";
  const name = appName(clientKind);
  document.title = count + (title ? `${title} · ${name}` : name);
});
</script>

<!-- A page that the browser keeps for Back keeps no incognito chat. -->
<svelte:window
  onhashchange={() => {
    if (location.hash) fragments++;
  }}
  onbeforeunload={(e) => {
    if (incognito.length) e.preventDefault();
  }}
  onpagehide={endIncognito}
/>
<svelte:document
  onvisibilitychange={() => (visible = document.visibilityState === "visible")}
/>

{#if route.page === "checkout_done"}
  <CheckoutDone />
{:else if route.page === "code"}
  {#key fragments}
    <CodePage app={route.app} />
  {/key}
{:else if handedBack}
  <main class="splash" id="main">
    <span class="wordmark"><Ghost />lexe.bot<DeploymentTag /></span>
    <p>
      Your wallet is connecting in your other lexe.bot tab, so you can close
      this tab.
    </p>
  </main>
{:else if route.page === "harness" && import.meta.env.DEV}
  {#await import("./harness/Harness.svelte") then { default: Harness }}
    <Harness />
  {/await}
{:else if loadError instanceof UnknownScenario}
  <Scenarios name={loadError.scenario} />
{:else if loadError}
  <main class="splash" id="main">
    <span class="wordmark"><Ghost />lexe.bot<DeploymentTag /></span>
    <p role="alert">lexe.bot couldn't start in this browser.</p>
    <button type="button" onclick={() => location.reload()}>Try again</button>
  </main>
{:else if route.page === "ask_reset"}
  <!-- Whatever the session, as a dead link's page leads here. -->
  <AskReset />
{:else if route.page === "reset" || route.page === "renewal"}
  {#key fragments}
    <LinkPage />
  {/key}
{:else if route.page === "waitlist"}
  <JoinWaitlist />
{:else if route.page === "waitlist_confirm" || route.page === "waitlist_leave"}
  {#key fragments}
    <WaitlistLink
      purpose={route.page === "waitlist_confirm" ? "confirm" : "leave"}
    />
  {/key}
{:else if startScreen}
  <SignedOut
    page={signedOutPage}
    notice={walletReturn !== null
      ? "Sign in to finish connecting your wallet."
      : addLink.secret
        ? "Sign in to add the computer."
        : null}
    gone={gone.notice?.message ?? null}
    error={session?.kind === "signed_out" || session?.kind === "open_elsewhere"
      ? session.error
      : null}
    unfinished={session?.kind === "signed_out" && session.sign_up_unfinished}
    working={session?.kind === "working" ? session : null}
    awaiting={session?.kind === "awaiting_code" ? session : null}
    recovery={session?.kind === "recovery_code" ? session : null}
    {elsewhere}
    keepUnlocked={session?.kind === "signed_out" ? session.keep_unlocked : null}
  />
{:else if !session || session.kind === "starting"}
  <!-- On the return page, through the hand-back and the load alike. -->
  <main class="splash" id="main" aria-busy="true">
    <span class="wordmark"><Ghost />lexe.bot<DeploymentTag /></span>
    <p class="muted">
      <Spinner size={14} />
      {walletReturn === null ? "Loading" : "Connecting your wallet"}
    </p>
  </main>
{:else if session.kind === "open_elsewhere"}
  <Notice
    title="lexe.bot is open in another tab"
    body={ELSEWHERE}
    error={session.error}
    action="Use here"
    onaction={() => dispatch({ kind: "use_here" })}
  />
{:else if session.kind === "failed"}
  <!-- A reset that fails says why in a new session: a page afresh. -->
  {#key session}
    <Notice
      title="lexe.bot couldn't open"
      body={session.unreadable ? UNREADABLE : FAILED}
      error={session.error}
      action="Reload"
      onaction={() => location.reload()}
      second={session.unreadable ? RESET : null}
    />
  {/key}
{:else if session.kind === "update_required"}
  <Notice
    title="Update lexe.bot"
    body={session.message}
    error={null}
    action="Reload"
    onaction={() => location.reload()}
  />
{:else if session.kind === "working" || session.kind === "locked"}
  <Locked
    account={session.kind === "locked" ? session.account : null}
    error={session.kind === "locked" ? session.error : null}
    working={session.kind === "working" ? session : null}
    keepUnlocked={session.kind === "locked" ? session.keep_unlocked : null}
  />
{:else if account}
  <Main {route} {account} />
{/if}

<div class="sr-only" role="status" aria-live="polite">{live.message}</div>
<Toaster />

<style>
  .splash {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-4);
    align-items: center;
    justify-content: center;
    padding: var(--space-4);
    text-align: center;
  }

  .splash .wordmark {
    --wordmark-size: 2rem;
  }

  .splash p {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
  }
</style>
