<script lang="ts">
import { type Snippet, tick } from "svelte";
import type {
  AccountView,
  ErrorView,
  HomeView,
  Intent,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import ModelPicker from "../chat/ModelPicker.svelte";
import HomeConnections from "../connections/HomeConnections.svelte";
import { creditLine } from "../credits/out";
import { openDesktopView } from "../desktop/open";
import { signOut } from "../lib/actions";
import { checkPassword } from "../lib/client";
import { device, type Theme } from "../lib/device.svelte";
import { followLink } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";
import HaltNotice from "../main/HaltNotice.svelte";
import {
  computerDeleted,
  diskRow,
  headLine,
  homeIcon,
  homeStatus,
  newComputer,
  removing,
} from "../main/homes";
import PairForm from "../main/PairForm.svelte";
import UpdateNotice from "../main/UpdateNotice.svelte";
import KeepUnlocked from "../session/KeepUnlocked.svelte";
import AccountNumber from "../ui/AccountNumber.svelte";
import { signInName } from "../ui/accountNumber";
import ClientBadge from "../ui/ClientBadge.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import PasswordField from "../ui/PasswordField.svelte";
import Spinner from "../ui/Spinner.svelte";
import AboutYou from "./AboutYou.svelte";
import { depositLines, depositWake } from "./deposit";
import EmailDialog from "./EmailDialog.svelte";
import HomeMemory from "./HomeMemory.svelte";
import HomeSecrets from "./HomeSecrets.svelte";
import NotifySetting from "./NotifySetting.svelte";
import RemoveEmail from "./RemoveEmail.svelte";
import RemoveHome from "./RemoveHome.svelte";
import ReplaceRecoveryCode from "./ReplaceRecoveryCode.svelte";
import SectionNav from "./SectionNav.svelte";
import { sandboxLine, stillAsking } from "./sandbox";
import { homeTitle } from "./sections";
import Verification from "./Verification.svelte";

/**
 * The account, its password and recovery code, its homes and pairing,
 * locking, signing out, and deleting the account, which `ondelete` asks for.
 */
let {
  account,
  menuButton,
  ondelete,
}: {
  account: AccountView;
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
  ondelete: () => void;
} = $props();

const THEMES: [Theme, string][] = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

let current = $state("");
let password = $state("");
let confirm = $state("");
let checked = $state(false);
/** How the last change ended: a weak new password, or a wrong current one. */
let failed = $state<ErrorView | null>(null);
let changed = $state(false);
/** "While you're away", where focus goes from the wake in it. */
let awayBlock = $state<HTMLElement>();

const mismatch = $derived(
  checked && confirm !== password ? "The passwords don't match." : "",
);
const verdict = $derived(checkPassword(password, null));
const defaultModel = $derived(views.models.find((m) => m.default)?.id ?? "");

function changePassword(e: SubmitEvent) {
  e.preventDefault();
  checked = true;
  changed = false;
  if (confirm !== password) return;
  dispatch({ kind: "change_password", current, password });
}

// A change's outcome, once: its error, or the fields clear.
$effect(() => {
  const outcome = views.passwordChanged;
  if (!outcome) return;
  views.passwordChanged = null;
  failed = outcome.error;
  changed = !outcome.error;
  if (!changed) return;
  current = password = confirm = "";
  checked = false;
});

/** Changes the account's `settings` by `change`, the rest as they are. */
function set(
  settings: SettingsView,
  change: Partial<Extract<Intent, { kind: "set_settings" }>>,
) {
  const { model, mode, send, memory } = settings;
  const kept = { model, mode, send: send.mode, memory };
  dispatch({ kind: "set_settings", ...kept, ...change });
}

/** Turns sending without asking off, or on once the user confirms. */
async function setSend(settings: SettingsView, input: HTMLInputElement) {
  // The switch shows the setting, so the tap is undone until the setting
  // moves it.
  const on = settings.send.mode === "auto";
  input.checked = on;
  if (on) return set(settings, { send: "ask" });

  const { title, body, action } = settings.send.confirm;
  if (!(await confirmDialog({ title, body, confirmLabel: action }))) return;
  // The others may have changed while it asked, so keep them as they are now.
  if (views.settings) set(views.settings, { send: "auto" });
}

/** The user asked to add or change the email. */
let editingEmail = $state(false);
const emailChange = $derived(account.email_change);
/** An add or a change of the email under way, which its dialog shows. */
const changingEmail = $derived(
  editingEmail ||
    emailChange?.kind === "sending" ||
    emailChange?.kind === "awaiting_code" ||
    emailChange?.kind === "confirming",
);
const removingEmail = $derived(emailChange?.kind === "removing");
/** The user asked to remove the email, which its dialog confirms. */
let confirmingRemoval = $state(false);

let emailActions = $state<HTMLElement>();
let finishingEmail = false;

// An add, a change or a removal of the email, once done, can take away the
// button that had focus, so focus goes to the row's first button: "Change",
// or "Add" after a removal. Nothing outside a modal dialog takes focus, so
// it waits for the dialog to close.
$effect(() => {
  const was = finishingEmail;
  finishingEmail =
    emailChange?.kind === "confirming" || emailChange?.kind === "removing";
  if (!was || emailChange) return;
  tick().then(() => emailActions?.querySelector("button")?.focus());
});

/** The user asked to replace the recovery code. */
let replacingCode = $state(false);
/** Whether lexe.bot took the new recovery code, as its dialog closed. */
let codeTaken = $state<"yes" | "maybe" | null>(null);
const codeChange = $derived(account.recovery_change?.kind);
/** A replacement of the recovery code under way, which its dialog shows. */
const changingCode = $derived(
  replacingCode ||
    codeChange === "stretching" ||
    codeChange === "showing" ||
    codeChange === "sending",
);

/** The home whose removal dialog shows. */
let removal = $state<string | null>(null);
const removalHome = $derived(views.homes.find((home) => home.id === removal));
let homesTitle = $state<HTMLElement>();
/** The page's scrolling box, for its nav. */
let page = $state<HTMLElement>();

// Once its home is gone, the dialog closes, and focus goes to the homes.
$effect(() => {
  if (removal && !removalHome) {
    removal = null;
    homesTitle?.focus();
  }
});

/** Wakes `home`, whose button goes as it wakes, so focus goes to `next`. */
function wake(home: HomeView, next: HTMLElement | null | undefined) {
  dispatch({ kind: "wake", home: home.id });
  next?.focus();
}
</script>

<div class="settings" bind:this={page}>
  <header class="settings-head">
    {@render menuButton?.()}
    <h1>Settings</h1>
  </header>

  <div class="body">
    {#if page}<SectionNav scroller={page} />{/if}
    <div class="sections">
      <section aria-labelledby="account-title">
        <h2 id="account-title" tabindex="-1">Account</h2>
        <dl>
          <dt>Account number</dt>
          <dd class="mono"><AccountNumber number={account.number} /></dd>
          <dt>Email</dt>
          <dd class="email">
            <span>{account.email ?? "None"}</span>
            {#if account.email_refused}
              <p class="refused">
                <Icon name="alert" size={14} />
                Mail to this address isn't getting through. Change it, or notices
                and a reset link won't reach you.
              </p>
            {/if}
            <div class="email-actions" bind:this={emailActions}>
              {#if account.email}
                <button
                  type="button"
                  class="secondary sm"
                  aria-label="Change email"
                  disabled={removingEmail}
                  onclick={() => (editingEmail = true)}
                >
                  Change
                </button>
                <!-- Busy, not disabled, so focus stays on it while it works. -->
                <button
                  type="button"
                  class="ghost sm"
                  aria-label="Remove email"
                  aria-disabled={removingEmail}
                  onclick={() => (confirmingRemoval = true)}
                >
                  {#if removingEmail}<Spinner size={12} />{/if}
                  Remove
                </button>
              {:else}
                <button
                  type="button"
                  class="secondary sm"
                  aria-label="Add email"
                  onclick={() => (editingEmail = true)}
                >
                  Add
                </button>
              {/if}
            </div>
            {#if account.email}
              <p class="hint">
                You sign in with it. Each sign-in with it takes a code from your
                inbox.
              </p>
            {/if}
          </dd>
          {#if views.credits}
            <dt>Credits</dt>
            <dd>
              <a href="/credits" onclick={(e) => followLink(e, "/credits")}>
                {creditLine(views.credits)}
              </a>
            </dd>
          {/if}
        </dl>
        {#if changingEmail}
          <EmailDialog {account} onclose={() => (editingEmail = false)} />
        {/if}
        {#if confirmingRemoval}
          <RemoveEmail {account} onclose={() => (confirmingRemoval = false)} />
        {/if}
      </section>

      <section aria-labelledby="password-title">
        <h2 id="password-title" tabindex="-1">Password</h2>
        <p class="muted small">
          Your password encrypts your account. Your recovery code stays the same
          when you change it. Changing your password signs out your other
          devices. Your agent keeps running.
        </p>
        <form class="password" onsubmit={changePassword}>
          <!-- For password managers, which file a password by its account. -->
          <input
            type="text"
            autocomplete="username"
            value={signInName(account)}
            hidden
            readonly
          />
          <PasswordField
            label="Current password"
            autocomplete="current-password"
            error={failed && failed.kind !== "password" ? failed.message : ""}
            bind:value={current}
          />
          <PasswordField
            label="New password"
            autocomplete="new-password"
            error={failed?.kind === "password" ? failed.message : ""}
            {verdict}
            bind:value={password}
          />
          <PasswordField
            label="Confirm new password"
            autocomplete="new-password"
            error={mismatch}
            bind:value={confirm}
          />
          <div class="row">
            <button
              type="submit"
              disabled={account.changing_password || !current || !password}
            >
              {#if account.changing_password}
                <Spinner size={14} /> Changing…
              {:else}
                Change password
              {/if}
            </button>
            {#if changed}
              <p class="done" role="status">
                <Icon name="check" size={16} /> Password changed
              </p>
            {/if}
          </div>
        </form>
      </section>

      <section aria-labelledby="recovery-title">
        <h2 id="recovery-title" tabindex="-1">Recovery code</h2>
        {#if codeTaken === "maybe"}
          <p class="refused" role="status">
            <Icon name="alert" size={14} />
            lexe.bot may have taken your new recovery code. Keep it, or make
            another to be sure.
          </p>
        {:else if account.no_recovery_code}
          <p class="refused">
            <Icon name="alert" size={14} />
            Your old recovery code no longer works. Make a new one.
          </p>
        {:else}
          <p class="muted small">
            If you lost your recovery code, or someone else may have seen it,
            replace it. The old one then stops working.
          </p>
        {/if}
        <div class="row">
          <button
            type="button"
            class="secondary"
            onclick={() => {
              codeTaken = null;
              replacingCode = true;
            }}
          >
            {account.no_recovery_code
              ? "Make a recovery code"
              : "Replace recovery code"}
          </button>
          {#if codeTaken === "yes"}
            <p class="done" role="status">
              <Icon name="check" size={16} /> New recovery code saved
            </p>
          {/if}
        </div>
        {#if changingCode}
          <ReplaceRecoveryCode
            {account}
            onclose={(taken) => {
              replacingCode = false;
              codeTaken = taken;
            }}
          />
        {/if}
      </section>

      {#if views.settings}
        {@const settings = views.settings}
        {@const toWake = depositWake(settings, views.homes, views.credits)}
        {@const deposit = depositLines(settings, toWake)}
        <AboutYou about={settings.about} />

        <section aria-labelledby="agent-title">
          <h2 id="agent-title" tabindex="-1">Agent</h2>
          <div class="field">
            <!-- The picker's own label says this, to a screen reader. -->
            <p class="label" aria-hidden="true">Model for new chats</p>
            <ModelPicker
              field
              models={views.models}
              value={settings.model ?? defaultModel}
              label="Model for new chats"
              onpick={(model) => set(settings, { model })}
            />
          </div>
          <fieldset class="choice">
            <legend>Before the agent changes things</legend>
            <label class="radio">
              <input
                type="radio"
                name="mode"
                checked={settings.mode === "ask"}
                onchange={() => set(settings, { mode: "ask" })}
              />
              Ask me first
            </label>
            <label class="radio">
              <input
                type="radio"
                name="mode"
                checked={settings.mode === "auto"}
                onchange={() => set(settings, { mode: "auto" })}
              />
              Go ahead without asking
            </label>
            {#if settings.mode === "auto"}
              {#each stillAsking(views.homes) as line (line)}
                <p class="hint asking">{line}</p>
              {/each}
            {/if}
            <label class="check send">
              <input
                type="checkbox"
                checked={settings.send.mode === "auto"}
                onchange={(e) => setSend(settings, e.currentTarget)}
              />
              <span>
                {settings.send.label}
                <span class="hint">{settings.send.detail}</span>
              </span>
            </label>
          </fieldset>
          <!-- What lexe.cloud holds of the cloud home, which nothing here
            changes. -->
          {#if deposit.length}
            <fieldset class="choice deposit" tabindex="-1" bind:this={awayBlock}>
              <legend>While you're away</legend>
              {#each deposit as line (line)}<p class="hint">{line}</p>{/each}
              {#if toWake}
                <button
                  type="button"
                  class="secondary sm"
                  onclick={() => wake(toWake.home, awayBlock)}
                >
                  {toWake.label}
                </button>
              {/if}
            </fieldset>
          {/if}
          <label class="check">
            <input
              type="checkbox"
              checked={settings.memory}
              onchange={(e) => set(settings, { memory: e.currentTarget.checked })}
            />
            <span>
              Remember across chats
              <span class="hint">
                When this is off, new chats start without the memory and
                your agent adds nothing to it. What is kept stays until you
                clear it.
              </span>
            </span>
          </label>
        </section>
      {/if}

      <section aria-labelledby="homes-title">
        <h2 id="homes-title" tabindex="-1" bind:this={homesTitle}>Homes</h2>
        <p class="muted small">
          Where the agent runs: lexe.bot's cloud computer, or your own machine
          with <code>lexebot</code>. New chats go to the one you choose.
        </p>
        <ul class="homes">
          {#each views.homes as home (home.id)}
            {@const status = homeStatus(home, views.credits)}
            {@const cloud = home.kind === "cloud"}
            {@const sandbox = sandboxLine(home)}
            {@const computer = computerDeleted(home) ?? newComputer(home)}
            <li class="home">
              <div class="home-head">
                <Icon name={homeIcon(home)} size={20} />
                <div class="home-text">
                  <h3 id={homeTitle(home)} tabindex="-1">{home.name}</h3>
                  <p class="muted small">{headLine(home, views.credits)}</p>
                </div>
                <span class={["pill", status.tone]}>{status.label}</span>
              </div>
              {#if sandbox}<p class="hint sandbox">{sandbox}</p>{/if}
              {#if computer}<p class="hint sandbox">{computer}</p>{/if}
              {#if home.state.kind === "halted"}
                <div class="halt">
                  <HaltNotice home={home.id} halt={home.state.halt} />
                </div>
              {/if}
              {#if home.update}
                <div class="update">
                  <UpdateNotice home={home.id} update={home.update} />
                </div>
              {/if}
              {#if home.disk}
                {@const disk = home.disk}
                {@const row = diskRow(home)}
                <div class="disk" id={row} tabindex="-1">
                  <p class="usage">
                    <span class="label" id="{row}-label">{disk.label}</span>
                    <span>{disk.usage}</span>
                  </p>
                  <div
                    class={["meter", disk.warning && "warn"]}
                    role="progressbar"
                    aria-labelledby="{row}-label"
                    aria-valuemin={0}
                    aria-valuemax={1}
                    aria-valuenow={disk.fraction}
                    aria-valuetext={disk.usage}
                  >
                    <span style:width="{disk.fraction * 100}%"></span>
                  </div>
                  {#if disk.warning}
                    <div class="callout warn" role="note">
                      <Icon name="alert" size={16} />
                      <div>
                        <p class="title">{disk.warning.title}</p>
                        <p>{disk.warning.body}</p>
                      </div>
                    </div>
                  {/if}
                </div>
              {/if}
              <div class="home-actions">
                <label class="radio">
                  <input
                    type="radio"
                    name="selected-home"
                    checked={home.selected}
                    onchange={() =>
                      dispatch({ kind: "select_home", home: home.id })}
                  />
                  New chats go here
                </label>
                {#if status.action?.kind === "wake"}
                  <button
                    type="button"
                    class="secondary sm"
                    onclick={(e) =>
                      wake(home, e.currentTarget.closest("li")?.querySelector("input"))}
                  >
                    {status.action.label}
                  </button>
                {:else if status.action?.kind === "credits"}
                  <a
                    class="button secondary sm"
                    href="/credits"
                    onclick={(e) => followLink(e, "/credits")}
                  >
                    See your credit
                  </a>
                {/if}
                {#if cloud}
                  <button
                    type="button"
                    class="secondary sm"
                    onclick={(e) =>
                      void openDesktopView(home.id, e.currentTarget)}
                  >
                    <Icon name="monitor" size={14} /> Desktop
                  </button>
                {/if}
                {#if home.deletion && !removing(home)}
                  <button
                    type="button"
                    class="ghost sm remove"
                    onclick={() => (removal = home.id)}
                  >
                    Remove this home
                  </button>
                {/if}
              </div>
              {#if home.state.kind === "unpaired"}
                <PairForm {home} />
              {/if}
              <HomeConnections {home} />
              {#if !removing(home)}
                <HomeMemory {home} on={views.settings?.memory ?? true} />
                <HomeSecrets {home} />
              {/if}
            </li>
          {/each}
        </ul>
        <a
          class="button secondary add"
          href="/add"
          onclick={(e) => followLink(e, "/add")}
        >
          <Icon name="plus" size={16} /> Add a computer
        </a>
        {#if removalHome?.deletion}
          <RemoveHome
            home={removalHome}
            deletion={removalHome.deletion}
            onclose={() => (removal = null)}
          />
        {/if}
      </section>

      {#if views.settings}
        <section aria-labelledby="verification-title">
          <h2 id="verification-title" tabindex="-1">Verification</h2>
          <Verification verification={views.settings.verification} />
        </section>
      {/if}

      <section aria-labelledby="device-title">
        <h2 id="device-title" tabindex="-1">This device</h2>
        <ClientBadge />
        <fieldset class="choice">
          <legend>Appearance</legend>
          {#each THEMES as [theme, label] (theme)}
            <label class="radio">
              <input
                type="radio"
                name="theme"
                checked={device.theme === theme}
                onchange={() => device.setTheme(theme)}
              />
              {label}
            </label>
          {/each}
        </fieldset>
        <NotifySetting />
        {#if account.keep_unlocked !== null}
          <KeepUnlocked
            bind:keep={
              () => account.keep_unlocked ?? false,
              (keep) => dispatch({ kind: "keep_unlocked", keep })
            }
            hint="Without it, lexe.bot asks for your password each time this page loads."
          />
        {/if}
        <p class="muted small">
          Lock to forget your keys here until you unlock with your password. Sign
          out to forget the account here altogether.
        </p>
        <div class="row">
          <button
            type="button"
            class="secondary"
            onclick={() => dispatch({ kind: "lock" })}
          >
            <Icon name="lock" size={16} /> Lock
          </button>
          <button type="button" class="secondary" onclick={() => signOut(account.email)}>
            <Icon name="log-out" size={16} /> Sign out
          </button>
        </div>
      </section>

      <section
        class="delete"
        id="delete-account"
        tabindex="-1"
        aria-label="Delete account"
      >
        <button type="button" class="secondary" onclick={ondelete}>
          Delete account
        </button>
      </section>
    </div>
  </div>
</div>

<style>
  .settings {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
    container: settings / inline-size;
  }

  .settings-head {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-5);
  }

  .settings-head h1 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    width: 100%;
    max-width: 40rem;
    margin: 0 auto;
    padding: var(--space-4) var(--gutter) var(--space-12);
  }

  /* The nav, where the page has room for it, beside the sections and centred
   * with them. The sections narrow from 37rem to 29rem for it, today's 40rem
   * to 32rem less their gutters: 44.5rem with the nav, the gap and padding. */
  .body > :global(nav) {
    display: none;
  }

  @container settings (width >= 44.5rem) {
    .body {
      display: grid;
      grid-template-columns: 11rem minmax(0, 37rem);
      gap: var(--space-8);
      justify-content: center;
      /* The head's, so the nav's words start under its title at the least. */
      padding: 0 var(--space-5);
    }

    .body > :global(nav) {
      display: block;
    }

    .sections {
      max-width: none;
      margin: 0;
      padding-inline: 0;
    }
  }

  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-6);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    /* A link's section stops where the nav's would, level with the nav. */
    scroll-margin-top: var(--space-4);
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-2) var(--space-6);
    margin: 0;
    font-size: var(--fs-sm);
  }

  dt {
    color: var(--text-muted);
  }

  dd {
    margin: 0;
    color: var(--text-strong);
    overflow-wrap: anywhere;
  }

  .email {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .email-actions {
    display: flex;
    gap: var(--space-2);
  }

  .refused {
    display: flex;
    gap: var(--space-1);
    align-items: flex-start;
    color: var(--warn-text);
    font-size: var(--fs-xs);
  }

  .refused > :global(svg) {
    flex: none;
    margin-top: 0.1rem;
  }

  .password {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    max-width: 24rem;
    margin-top: var(--space-2);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
  }

  .done {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    color: var(--ok-text);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .homes {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .home {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .home-head {
    display: flex;
    gap: var(--space-3);
    align-items: flex-start;
  }

  .home-head > :global(svg) {
    margin-top: 0.15rem;
    color: var(--text-muted);
  }

  /* Under the home's name, past its icon. */
  .sandbox,
  .halt,
  .update,
  .disk {
    margin-left: calc(20px + var(--space-3));
  }

  .disk {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .usage {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    justify-content: space-between;
    color: var(--text);
    font-size: var(--fs-sm);
  }

  .usage .label,
  .disk .title {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .home-text {
    flex: 1;
    min-width: 0;
  }

  .home-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
    justify-content: space-between;
  }

  .home-actions .remove,
  .delete button {
    color: var(--bad);
  }

  .delete {
    align-items: flex-start;
  }

  .add {
    align-self: flex-start;
  }

  .choice {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: 0;
  }

  .choice legend {
    margin-bottom: var(--space-2);
    padding: 0;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .check .hint {
    display: block;
    font-weight: 400;
  }

  .send {
    margin-top: var(--space-2);
  }

  .deposit button {
    align-self: flex-start;
  }

  .radio {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text);
    font-size: var(--fs-sm);
    cursor: pointer;
  }

  /* Under the choice's words, past its button. */
  .asking {
    margin-left: calc(1rem + var(--space-2));
  }

  .radio input {
    width: 1rem;
    height: 1rem;
    min-height: 0;
    margin: 0;
    accent-color: var(--text-strong);
  }

  @media (max-width: 639px) {
    section {
      padding: var(--space-5) var(--space-4);
    }
  }
</style>
