<script lang="ts">
import type { Attachment } from "svelte/attachments";
import Icon from "./Icon.svelte";
import type { IconName } from "./icons";
import { dismissToast, type Toast, toasts } from "./toast.svelte";

/**
 * Shows each `toast()` at the top of the screen, newest last. Mounted once,
 * in App.
 *
 * A modal dialog stands in the browser's top layer, above any `z-index`, so
 * the toaster is a popover there too, raised over each dialog. A browser
 * without popovers leaves it under a dialog's backdrop. Either way, all
 * outside the dialog is inert, so there its toasts take no click or hover
 * and go on their timeouts.
 */

const ICONS: Record<NonNullable<Toast["tone"]>, IconName> = {
  info: "alert",
  success: "check",
  error: "alert",
};

let toaster: HTMLElement;
let hovered = $state(false);

/**
 * Shows the toaster again, last and so uppermost in the top layer, over any
 * modal dialog open now.
 */
function raise() {
  toaster.hidePopover?.();
  toaster.showPopover?.();
}

// Raised as toasts come and go, and as a dialog opens or closes over them.
$effect(() => {
  if (toasts.length) raise();
});
$effect(() => {
  const dialogs = new MutationObserver(() => {
    if (toasts.length) raise();
  });
  dialogs.observe(document.body, { attributeFilter: ["open"], subtree: true });
  return () => dialogs.disconnect();
});

/** Closes `toast` after its timeout, which pauses while toasts are hovered. */
function autoDismiss(toast: Toast): Attachment {
  let remaining = toast.timeoutMs;
  return () => {
    if (hovered) return;
    const started = Date.now();
    const timer = setTimeout(() => dismissToast(toast.id), remaining);
    return () => {
      clearTimeout(timer);
      remaining -= Date.now() - started;
    };
  };
}
</script>

<section
  bind:this={toaster}
  class="toaster"
  popover="manual"
  aria-label="Notifications"
  aria-live="polite"
  onpointerenter={() => (hovered = true)}
  onpointerleave={() => (hovered = false)}
>
  {#each toasts as toast (toast.id)}
    {@const tone = toast.tone ?? "info"}
    <div class="toast {tone}" {@attach autoDismiss(toast)}>
      <Icon name={ICONS[tone]} size={16} />
      <p>{toast.message}</p>
      {#if toast.action}
        {@const action = toast.action}
        <button
          type="button"
          class="ghost sm action"
          onclick={() => {
            dismissToast(toast.id);
            action.run();
          }}
        >
          {action.label}
        </button>
      {/if}
      <button
        type="button"
        class="ghost icon sm"
        aria-label="Dismiss"
        onclick={() => dismissToast(toast.id)}
      >
        <Icon name="x" size={14} />
      </button>
    </div>
  {/each}
</section>

<style>
  .toaster {
    /* Clears the browser's style for a popover. */
    inset: auto;
    margin: 0;
    border: 0;
    padding: 0;
    overflow: visible;
    background: none;
    color: inherit;
    position: fixed;
    top: calc(var(--space-4) + env(safe-area-inset-top));
    left: 50%;
    /* Above the page where the browser has no popovers. */
    z-index: 50;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: min(26rem, calc(100vw - 2rem));
    transform: translateX(-50%);
    pointer-events: none;
  }

  .toast {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-lg);
    color: var(--text-strong);
    font-size: var(--fs-sm);
    pointer-events: auto;
    animation: drop var(--dur) var(--ease);
  }

  .toast > :global(svg) {
    color: var(--text-muted);
  }

  .toast.success > :global(svg) {
    color: var(--ok-text);
  }

  .toast.error > :global(svg) {
    color: var(--bad);
  }

  p {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  button {
    color: var(--text-muted);
  }

  button.action {
    color: var(--accent);
  }
</style>
