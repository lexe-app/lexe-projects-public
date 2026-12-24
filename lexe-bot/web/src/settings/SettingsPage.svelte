<script lang="ts">
import { type Snippet, tick } from "svelte";
import type {
  AccountView,
  ErrorView,
  FileCache,
  HomeView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import ModelPicker from "../chat/ModelPicker.svelte";
import { showsConnections } from "../connections/connections";
import HomeConnections from "../connections/HomeConnections.svelte";
import { openDesktopView } from "../desktop/open";
import { signOut } from "../lib/actions";
import { checkPassword } from "../lib/client";
import { device, type Theme } from "../lib/device.svelte";
import { canNotify } from "../lib/notices.svelte";
import { followLink, navigate } from "../lib/router.svelte";
import { dispatch, setSettings, views } from "../lib/views.svelte";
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
import MacApp from "../ui/MacApp.svelte";
import PasswordField from "../ui/PasswordField.svelte";
import Spinner from "../ui/Spinner.svelte";
import AboutYou from "./AboutYou.svelte";
import { ABOUT_TITLE } from "./about";
import { depositLines, depositWake } from "./deposit";
import EmailDialog from "./EmailDialog.svelte";
import { fiveClicks } from "./fiveClicks";
import HomeMemory from "./HomeMemory.svelte";
import HomeSecrets from "./HomeSecrets.svelte";
import NotifySetting from "./NotifySetting.svelte";
import RemoveEmail from "./RemoveEmail.svelte";
import RemoveHome from "./RemoveHome.svelte";
import ReplaceRecoveryCode from "./ReplaceRecoveryCode.svelte";
import SectionNav from "./SectionNav.svelte";
import { sandboxLine, stillAsking } from "./sandbox";
import { ADD_EMAIL, homeTitle } from "./sections";
import Verification from "./Verification.svelte";
import { INTRO as VERIFICATION_INTRO } from "./verification";

/**
 * The account (its number, email, password and recovery code, what the user
 * set about themselves, and deleting it, which `ondelete` asks for), its
 * agent, its homes and pairing, this device, with locking and signing out,
 * and Verification. Each section's title, with what it says of the section,
 * stands over its card, or its cards, which hold their own titles.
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
const FILE_CACHES: [FileCache, string][] = [
  ["off", "Off"],
  ["mb100", "100 MB"],
  ["mb500", "500 MB"],
  ["gb1", "1 GB"],
];

let current = $state("");
let password = $state("");
let confirm = $state("");
let checked = $state(false);
/** How the last change ended: a weak new password, or a wrong current one. */
let failed = $state<ErrorView | null>(null);
let changed = $state(false);
/** The password's form is open, from "Change password" until it changes. */
let changingPassword = $state(false);
let changePasswordButton = $state<HTMLButtonElement>();
/** "While you're away", where focus goes from the wake in it. */
let awayBlock = $state<HTMLElement>();
/** "Ask me first", of sending mail and invites. */
let askToSend = $state<HTMLInputElement>();

const mismatch = $derived(
  checked && confirm !== password ? "The passwords don't match." : "",
);
const verdict = $derived(checkPassword(password, null));

function changePassword(e: SubmitEvent) {
  e.preventDefault();
  checked = true;
  changed = false;
  if (confirm !== password) return;
  dispatch({ kind: "change_password", current, password });
}

// A change's outcome, once: its error, or the form closes.
$effect(() => {
  const outcome = views.passwordChanged;
  if (!outcome) return;
  views.passwordChanged = null;
  failed = outcome.error;
  changed = !outcome.error;
  if (changed) void closePasswordForm();
});

/** Opens the password's form, at its first field. */
async function openPasswordForm() {
  changingPassword = true;
  changed = false;
  await tick();
  const field = "form.password [autocomplete=current-password]";
  document.querySelector<HTMLInputElement>(field)?.focus();
}

/** Closes the password's form, empty, and focuses the button that opens it. */
async function closePasswordForm() {
  changingPassword = false;
  current = password = confirm = "";
  checked = false;
  failed = null;
  await tick();
  changePasswordButton?.focus();
}

/** Has sending go ahead without asking, once the user confirms. */
async function sendUnasked({ send }: SettingsView) {
  // The radios show the setting, so "Ask me first" stays chosen until the
  // setting moves.
  if (askToSend) askToSend.checked = true;
  const { title, body, action } = send.confirm;
  if (!(await confirmDialog({ title, body, confirmLabel: action }))) return;
  // The others may have changed while it asked, so keep them as they are now.
  if (views.settings) setSettings(views.settings, { send: "auto" });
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

const versionClicked = fiveClicks(() => navigate("/debug"));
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
        <div class="cards">
          <section class="card number" aria-labelledby="number-title">
            <h3 id="number-title">Account number</h3>
            <p class="value mono">
              <AccountNumber number={account.number} />
            </p>
          </section>

          <section class="card" aria-labelledby="email-title">
            <h3 id="email-title">Email</h3>
            <div class="line email">
              <div class="line-head">
                <p class={["value", !account.email && "muted"]}>
                  {account.email ?? "None"}
                </p>
                <div class="line-actions" bind:this={emailActions}>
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
                    <!-- Busy, not disabled, so focus stays on it while it
                      works. -->
                    <button
                      type="button"
                      class="ghost sm end"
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
                      id={ADD_EMAIL}
                      aria-label="Add email"
                      onclick={() => (editingEmail = true)}
                    >
                      Add
                    </button>
                  {/if}
                </div>
              </div>
              {#if account.email}
                <p class="hint">
                  You sign in with this email. Each sign-in with the email
                  takes a code from your inbox.
                </p>
              {/if}
              {#if account.email_refused}
                <p class="refused">
                  <Icon name="alert" size={14} />
                  Mail to this address isn't getting through. Change the
                  address, or notices and a reset link won't reach you.
                </p>
              {/if}
            </div>
            {#if changingEmail}
              <EmailDialog {account} onclose={() => (editingEmail = false)} />
            {/if}
            {#if confirmingRemoval}
              <RemoveEmail
                {account}
                onclose={() => (confirmingRemoval = false)}
              />
            {/if}
          </section>

          <section class="card" aria-labelledby="password-title">
            <h3 id="password-title">Password</h3>
            {#if !changingPassword}
              <div class="row">
                <button
                  type="button"
                  class="secondary sm"
                  bind:this={changePasswordButton}
                  onclick={openPasswordForm}
                >
                  Change password
                </button>
                {#if changed}
                  <p class="done" role="status">
                    <Icon name="check" size={16} /> Password changed
                  </p>
                {/if}
              </div>
            {:else}
              <p class="muted small">
                Your password encrypts your account. Changing your password
                signs out your other devices, but your recovery code stays the
                same and your agent keeps running.
              </p>
              <form class="password" onsubmit={changePassword}>
                <!-- For password managers, which file a password by its
                  account. -->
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
                  error={failed && failed.kind !== "password"
                    ? failed.message
                    : ""}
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
                    disabled={account.changing_password ||
                      !current ||
                      !password}
                  >
                    {#if account.changing_password}
                      <Spinner size={14} /> Changing…
                    {:else}
                      Change password
                    {/if}
                  </button>
                  <button
                    type="button"
                    class="ghost"
                    disabled={account.changing_password}
                    onclick={closePasswordForm}
                  >
                    Cancel
                  </button>
                </div>
              </form>
            {/if}
          </section>

          <section class="card" aria-labelledby="recovery-title">
            <h3 id="recovery-title">Recovery code</h3>
            {#if codeTaken === "maybe"}
              <p class="refused" role="status">
                <Icon name="alert" size={14} />
                lexe.bot may have saved your new recovery code. Keep the new
                code, or make another code to be sure.
              </p>
            {:else if account.no_recovery_code}
              <p class="refused">
                <Icon name="alert" size={14} />
                Your old recovery code no longer works. Make a new code.
              </p>
            {:else}
              <p class="hint">
                If you lost your recovery code, or someone else may have seen
                the code, replace the code. The old code then stops working.
              </p>
            {/if}
            <div class="row">
              <button
                type="button"
                class="secondary sm"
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
            <section class="card" aria-labelledby={ABOUT_TITLE}>
              <h3 id={ABOUT_TITLE} tabindex="-1">About you</h3>
              <p class="muted small">
                Your agent uses this name and time zone in every chat. You can
                also tell your agent to change the name or time zone.
              </p>
              <AboutYou about={views.settings.about} />
            </section>
          {/if}
        </div>

        <section class="delete" aria-label="Delete account">
          <button type="button" class="secondary" onclick={ondelete}>
            Delete account
          </button>
        </section>
      </section>

      {#if views.settings}
        {@const settings = views.settings}
        {@const toWake = depositWake(settings, views.homes, views.credits)}
        {@const deposit = depositLines(settings, toWake)}
        <section aria-labelledby="agent-title">
          <h2 id="agent-title" tabindex="-1">Agent</h2>
          <div class="cards">
            <section class="card" aria-labelledby="model-title">
              <h3 id="model-title">Model for new chats</h3>
              <ModelPicker
                field
                models={views.models}
                value={settings.new_chat_model}
                label="Model for new chats"
                lastUsed={{
                  chosen: !settings.model_fixed,
                  onpick: () => setSettings(settings, { model_fixed: false }),
                }}
                onpick={(model) =>
                  setSettings(settings, { model, model_fixed: true })}
              />
            </section>

            <section class="card" aria-labelledby="approvals-title">
              <h3 id="approvals-title">Approvals</h3>
              <div class="apart">
                <fieldset class="choice">
                  <legend>Before the agent changes things</legend>
                  <label class="radio">
                    <input
                      type="radio"
                      name="mode"
                      checked={settings.mode === "ask"}
                      onchange={() => setSettings(settings, { mode: "ask" })}
                    />
                    Ask me first
                  </label>
                  <label class="radio">
                    <input
                      type="radio"
                      name="mode"
                      checked={settings.mode === "auto"}
                      onchange={() => setSettings(settings, { mode: "auto" })}
                    />
                    Go ahead without asking
                  </label>
                  {#if settings.mode === "auto"}
                    {#each stillAsking(views.homes) as line (line)}
                      <p class="hint asking">{line}</p>
                    {/each}
                  {/if}
                </fieldset>
                <!-- A mail sent can't be taken back, so going ahead asks
                  first. -->
                <fieldset class="choice" aria-describedby="send-hint">
                  <legend>{settings.send.label}</legend>
                  <label class="radio">
                    <input
                      type="radio"
                      name="send"
                      checked={settings.send.mode === "ask"}
                      onchange={() => setSettings(settings, { send: "ask" })}
                      bind:this={askToSend}
                    />
                    Ask me first
                  </label>
                  <label class="radio">
                    <input
                      type="radio"
                      name="send"
                      checked={settings.send.mode === "auto"}
                      onchange={() => sendUnasked(settings)}
                    />
                    Go ahead without asking
                  </label>
                  <p class="hint" id="send-hint">{settings.send.detail}</p>
                </fieldset>
              </div>
            </section>

            <!-- What lexe.cloud holds of the cloud home, which nothing here
              changes. -->
            {#if deposit.length}
              <section
                class="card deposit"
                aria-labelledby="away-title"
                tabindex="-1"
                bind:this={awayBlock}
              >
                <h3 id="away-title">While you're away</h3>
                <div class="choice">
                  {#each deposit as line (line)}
                    <p class="hint">{line}</p>
                  {/each}
                  {#if toWake}
                    <button
                      type="button"
                      class="secondary sm"
                      onclick={() => wake(toWake.home, awayBlock)}
                    >
                      {toWake.label}
                    </button>
                  {/if}
                </div>
              </section>
            {/if}

            <section class="card" aria-labelledby="memory-title">
              <h3 id="memory-title">Memory</h3>
              <label class="check">
                <input
                  type="checkbox"
                  checked={settings.memory}
                  onchange={(e) =>
                    setSettings(settings, { memory: e.currentTarget.checked })}
                />
                <span>
                  Remember across chats
                  <span class="hint">
                    When this setting is off, new chats start without the
                    memory, and your agent adds nothing to the memory. The
                    memory stays until you clear it.
                  </span>
                </span>
              </label>
            </section>
          </div>
        </section>
      {/if}

      <section aria-labelledby="homes-title">
        <div class="section-head">
          <h2 id="homes-title" tabindex="-1" bind:this={homesTitle}>Homes</h2>
          <p class="muted small">
            A home is where the agent runs: Cloud, or your own computer with
            <code>lexebot</code>. New chats go to the home you choose.
          </p>
        </div>
        <ul class="cards">
          {#each views.homes as home (home.id)}
            {@const status = homeStatus(home, views.credits)}
            {@const cloud = home.kind === "cloud"}
            {@const sandbox = sandboxLine(home)}
            {@const computer = computerDeleted(home) ?? newComputer(home)}
            <li class="card home">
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
                <div class="buttons">
                  {#if status.action?.kind === "wake"}
                    <button
                      type="button"
                      class="secondary sm"
                      onclick={(e) =>
                        wake(
                          home,
                          e.currentTarget.closest("li")?.querySelector("input"),
                        )}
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
                      class="ghost sm end"
                      onclick={() => (removal = home.id)}
                    >
                      Remove this home
                    </button>
                  {/if}
                </div>
              </div>
              {#if home.state.kind === "unpaired"}
                <PairForm {home} />
              {/if}
              {#if home.disk}
                {@const disk = home.disk}
                {@const row = diskRow(home)}
                <div class="part">
                  <div class="disk" id={row} tabindex="-1">
                    <div class="usage">
                      <h4 id="{row}-label">{disk.label}</h4>
                      <span>{disk.usage}</span>
                    </div>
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
                </div>
              {/if}
              {#if showsConnections(home)}
                <div class="part"><HomeConnections {home} /></div>
              {/if}
              {#if !removing(home)}
                <div class="part">
                  <HomeMemory {home} on={views.settings?.memory ?? true} />
                </div>
                <div class="part"><HomeSecrets {home} /></div>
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

      <section aria-labelledby="device-title">
        <div class="section-head">
          <h2 id="device-title" tabindex="-1">This device</h2>
          <ClientBadge />
          <MacApp class="muted small" />
        </div>
        <div class="cards">
          <section class="card" aria-labelledby="appearance-title">
            <h3 id="appearance-title">Appearance</h3>
            <fieldset class="choice" aria-labelledby="appearance-title">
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
          </section>

          {#if canNotify()}
            <section class="card" aria-labelledby="notifications-title">
              <h3 id="notifications-title">Notifications</h3>
              <NotifySetting />
            </section>
          {/if}

          <section class="card" aria-labelledby="copies-title">
            <h3 id="copies-title">Copies of files</h3>
            <fieldset
              class="choice"
              aria-labelledby="copies-title"
              aria-describedby="file-cache-hint"
            >
              {#each FILE_CACHES as [size, label] (size)}
                <label class="radio">
                  <input
                    type="radio"
                    name="file-cache"
                    checked={account.file_cache === size}
                    onchange={() => dispatch({ kind: "set_file_cache", size })}
                  />
                  {label}
                </label>
              {/each}
              <p class="hint" id="file-cache-hint">
                Files you open on Cloud stay on this device, so that they open
                while Cloud sleeps. When the copies run out of room, the files
                opened longest ago are removed first.
              </p>
            </fieldset>
          </section>

          <section class="card" aria-labelledby="lock-title">
            <h3 id="lock-title">Lock and sign out</h3>
            <div class="apart">
              {#if account.keep_unlocked !== null}
                <KeepUnlocked
                  bind:keep={
                    () => account.keep_unlocked ?? false,
                    (keep) => dispatch({ kind: "keep_unlocked", keep })
                  }
                  hint="Otherwise, you enter your password each time this page loads."
                />
              {/if}
              <div class="leave">
                <p class="hint">
                  Lock keeps the account on this device, locked until you enter
                  your password. Sign out removes the account from this device.
                </p>
                <div class="row">
                  <button
                    type="button"
                    class="secondary sm"
                    onclick={() => dispatch({ kind: "lock" })}
                  >
                    <Icon name="lock" size={16} /> Lock
                  </button>
                  <button
                    type="button"
                    class="secondary sm"
                    onclick={() => signOut(account.email)}
                  >
                    <Icon name="log-out" size={16} /> Sign out
                  </button>
                </div>
              </div>
            </div>
          </section>
        </div>
      </section>

      {#if views.settings}
        <section aria-labelledby="verification-title">
          <div class="section-head">
            <h2 id="verification-title" tabindex="-1">Verification</h2>
            <p class="muted small">{VERIFICATION_INTRO}</p>
          </div>
          <div class="card">
            <Verification verification={views.settings.verification} />
          </div>
        </section>

        <!-- Five clicks open the Debug page, which stays hidden, so this is
             no control. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
        <!-- biome-ignore lint/a11y/noStaticElementInteractions: as above. -->
        <div
          class="version muted small"
          onclick={(e) => versionClicked(e.timeStamp)}
        >
          {views.settings.version}
        </div>
      {/if}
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

  /* A card's padding, which its parts' rules reach across. */
  .sections {
    --pad-block: var(--space-6);
    --pad-inline: var(--space-6);

    display: flex;
    flex-direction: column;
    gap: var(--space-12);
    width: 100%;
    max-width: 40rem;
    margin: 0 auto;
    padding: var(--space-4) var(--gutter) var(--space-12);
  }

  /* The nav, where the page has room for it, beside the sections and centred
   * with them. The sections narrow from 37rem to 29rem for it, today's 40rem
   * to 32rem less their gutters: 45.5rem with the nav, the gap and padding. */
  .body > :global(nav) {
    display: none;
  }

  @container settings (width >= 45.5rem) {
    .body {
      display: grid;
      grid-template-columns: 12rem minmax(0, 37rem);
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

  /* A section: its title on the page, then its card or cards. */
  .sections > section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    /* A link's section stops where the nav's would, level with the nav. */
    scroll-margin-top: var(--space-4);
  }

  .sections > section > h2,
  .section-head {
    padding-inline: var(--pad-inline);
  }

  .section-head {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .cards {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .card {
    --gap: var(--space-3);

    display: flex;
    flex-direction: column;
    gap: var(--gap);
    padding: var(--pad-block) var(--pad-inline);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  /* The account number, at the right of its title, or under it where they
   * don't fit. */
  .number {
    flex-flow: row wrap;
    gap: var(--gap) var(--space-4);
    align-items: baseline;
    justify-content: space-between;
  }

  /* The settings of one card, further from each other than their own parts
   * are. */
  .apart {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }

  .leave {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  /* A part of a card, under a rule from edge to edge, as far from it on
   * each side as the card's edges are from its words. */
  .part {
    margin-top: calc(var(--pad-block) - var(--gap));
    margin-inline: calc(-1 * var(--pad-inline));
    padding: var(--pad-block) var(--pad-inline) 0;
    border-top: 1px solid var(--border);
  }

  .part :global(h4) {
    font-size: var(--fs-sm);
    font-weight: var(--fw-strong);
  }

  /* The email: its value, its buttons at the right, or under it where they
   * don't fit. */
  .line {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .line-head {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
  }

  .line .value {
    flex: 1 1 auto;
    min-width: 0;
  }

  /* The number too, which `.mono` alone would make smaller. */
  .card .value {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .card .value.muted {
    color: var(--text-muted);
  }

  .line-actions {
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

  .home-head {
    display: flex;
    gap: var(--space-3);
    align-items: flex-start;
  }

  .home-head > :global(svg) {
    margin-top: 0.15rem;
    color: var(--text-muted);
  }

  .home-text {
    flex: 1;
    min-width: 0;
  }

  /* Under the home's name, past its icon. */
  .sandbox,
  .halt,
  .update {
    margin-left: calc(20px + var(--space-3));
  }

  .home-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
    justify-content: space-between;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .disk {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .disk:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: var(--space-1);
  }

  .usage {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    align-items: baseline;
    justify-content: space-between;
    color: var(--text);
    font-size: var(--fs-sm);
  }

  .disk .title {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  /* Further from the cards than they are from each other. */
  .delete {
    display: flex;
    margin-top: var(--space-3);
  }

  .delete button {
    color: var(--bad);
  }

  .add,
  .version {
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

  /* A checkbox's row as a radio's: its words are an option's, not a name's. */
  .settings :global(.check) {
    gap: var(--space-2);
    color: var(--text);
    font-weight: 400;
  }

  .settings :global(.check input) {
    width: 1rem;
    height: 1rem;
  }

  /* A connection's grants are options too. */
  .settings :global(label.grant .name) {
    font-weight: 400;
  }

  .check .hint {
    display: block;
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
    .sections {
      --pad-block: var(--space-5);
      --pad-inline: var(--space-4);
    }
  }
</style>
