<script lang="ts">
import type { ErrorView, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import AccountNumber from "../ui/AccountNumber.svelte";
import { bareAccountNumber } from "../ui/accountNumber";
import PasswordField from "../ui/PasswordField.svelte";
import { refocusAfterWork } from "../ui/refocus.svelte";
import AuthLayout from "./AuthLayout.svelte";
import KeepUnlocked from "./KeepUnlocked.svelte";
import Progress from "./Progress.svelte";

/**
 * The account on this device, locked: its password unlocks it, or the user
 * signs out. While it unlocks, the steps show in the form's place.
 */
let {
  account,
  error,
  working,
  keepUnlocked = null,
}: {
  /** The account number; none while it unlocks. */
  account: string | null;
  error: ErrorView | null;
  /** The unlock, while it works. */
  working: Extract<SessionView, { kind: "working" }> | null;
  /** This browser's choice to keep the account unlocked, if it has one. */
  keepUnlocked?: boolean | null;
} = $props();

let password = $state("");
/** The box's choice, sent with the unlock. */
let keep = $derived(keepUnlocked ?? false);
let form = $state<HTMLFormElement>();
refocusAfterWork(() => !!working, () => form);

function unlock(e: SubmitEvent) {
  e.preventDefault();
  if (keepUnlocked !== null && keep !== keepUnlocked) {
    dispatch({ kind: "keep_unlocked", keep });
  }
  dispatch({ kind: "unlock", password });
}
</script>

<AuthLayout>
  {#if working}<Progress {working} />{/if}
  <form
    class="locked"
    hidden={!!working}
    onsubmit={unlock}
    bind:this={form}
  >
    <h1>Unlock lexe.bot</h1>
    {#if account}
      <p class="lead">
        Account <span class="mono"><AccountNumber number={account} /></span> is
        locked on this device.
      </p>
    {/if}
    <!-- For password managers, which file a password by its account. -->
    <input
      type="text"
      autocomplete="username"
      value={account ? bareAccountNumber(account) : ""}
      hidden
      readonly
    />
    <PasswordField
      label="Password"
      autocomplete="current-password"
      error={error?.message ?? ""}
      focus
      bind:value={password}
    />
    {#if keepUnlocked !== null}<KeepUnlocked bind:keep />{/if}
    <button type="submit" class="wide" disabled={!password}>Unlock</button>
    <p class="other">
      Not you?
      <button
        type="button"
        class="link"
        onclick={() => dispatch({ kind: "sign_out" })}
      >
        Sign out
      </button>
    </p>
  </form>
</AuthLayout>

<style>
  .locked {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .locked[hidden] {
    display: none;
  }

  h1 {
    font-size: var(--fs-xl);
  }

  .lead {
    margin-top: calc(-1 * var(--space-3));
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .other {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-align: center;
  }
</style>
