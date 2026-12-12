<script lang="ts">
import type { Attachment } from "svelte/attachments";
import Icon, { type IconName } from "./Icon.svelte";
import { dismissToast, type Toast, toasts } from "./toast.svelte";

/**
 * Shows each `toast()` at the top of the screen, newest last. Mounted once,
 * in App.
 */

const ICONS: Record<NonNullable<Toast["tone"]>, IconName> = {
  info: "alert",
  success: "check",
  error: "alert",
};

let hovered = $state(false);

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
  class="toaster"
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
    position: fixed;
    top: calc(var(--space-4) + env(safe-area-inset-top));
    left: 50%;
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
</style>
