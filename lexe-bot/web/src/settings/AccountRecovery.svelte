<script lang="ts">
import { untrack } from "svelte";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import ReplaceRecoveryCode from "./ReplaceRecoveryCode.svelte";

/** The account's recovery code status and the way to replace it. */
let {
  account,
  replace = false,
}: {
  account: AccountView;
  /** Open the replacement dialog on arrival from a warning. */
  replace?: boolean;
} = $props();

/** The user asked to replace the recovery code. */
let replacingCode = $state(untrack(() => replace));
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
</script>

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

<style>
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
</style>
