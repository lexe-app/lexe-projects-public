<script lang="ts">
import { device } from "../lib/device.svelte";

/**
 * Whether a turn's end, or its ask for an OK, notifies while the page goes
 * unseen. Turning it on asks the browser's permission, from the click. While
 * the browser refuses, the setting stays off and says why. For a browser that
 * has notifications.
 */

const BLOCKED =
  "Your browser blocks notifications from lexe.bot. Allow notifications " +
  "for this site in your browser's settings, then turn this setting on.";
const DISMISSED =
  "Your browser didn't allow notifications. To try again, turn this " +
  "setting on.";

let permission = $state(Notification.permission);
/** Why it is off, once the browser refused it. */
let refused = $state(
  device.notify && Notification.permission === "denied" ? BLOCKED : "",
);
const on = $derived(device.notify && permission === "granted");

async function toggle(input: HTMLInputElement) {
  // The box shows the setting, so the click is undone until the setting
  // moves it.
  const wanted = input.checked;
  input.checked = on;
  if (!wanted) return device.setNotify(false);
  permission = await Notification.requestPermission();
  const granted = permission === "granted";
  refused = granted ? "" : permission === "denied" ? BLOCKED : DISMISSED;
  device.setNotify(granted);
}
</script>

<div class="notify">
  <label class="check">
    <input
      type="checkbox"
      checked={on}
      aria-describedby={refused ? "notify-refused" : undefined}
      onchange={(e) => toggle(e.currentTarget)}
    />
    <span>
      Notify me when the agent finishes or needs my OK
      <span class="hint">While lexe.bot is open in a tab.</span>
    </span>
  </label>
  {#if refused}
    <p class="hint refused" id="notify-refused" role="status">{refused}</p>
  {/if}
</div>

<style>
  .notify {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .check .hint {
    display: block;
    font-weight: 400;
  }

  /* Under the box's words, past the box. */
  .refused {
    margin-left: calc(1rem + var(--space-2));
    color: var(--warn-text);
  }
</style>
