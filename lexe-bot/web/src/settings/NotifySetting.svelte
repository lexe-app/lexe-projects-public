<script lang="ts">
import { device } from "../lib/device.svelte";
import {
  notificationPermission,
  requestNotificationPermission,
} from "./notificationPermission.svelte";

/** Notification choice for this browser, remembered while permission is blocked. */
const BLOCKED =
  "Your browser blocks notifications from lexe.bot. Allow notifications " +
  "for this site in your browser's settings.";
const DISMISSED =
  "Your browser didn't allow notifications. To try again, turn this " +
  "setting on.";

let dismissed = $state(false);
let asking = $state(false);
const refused = $derived(
  device.notify && notificationPermission() === "denied"
    ? BLOCKED
    : dismissed ? DISMISSED : "",
);

async function toggle(wanted: boolean) {
  dismissed = false;
  device.setNotify(wanted);
  if (!wanted || notificationPermission() !== "default") return;
  asking = true;
  try {
    dismissed = (await requestNotificationPermission()) === "default";
  } catch {
    dismissed = true;
  } finally {
    asking = false;
    if (dismissed) device.setNotify(false);
  }
}
</script>

<div class="notify">
  <label class="check">
    <input
      type="checkbox"
      checked={device.notify}
      disabled={asking}
      aria-describedby={refused ? "notify-refused" : undefined}
      onchange={(e) => toggle(e.currentTarget.checked)}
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
