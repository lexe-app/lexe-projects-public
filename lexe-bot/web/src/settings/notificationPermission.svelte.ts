import { createSubscriber } from "svelte/reactivity";
import { canNotify } from "../lib/notices.svelte";

let refresh = () => {};

// Watch permission changes and reread on focus or visibility changes for browsers missing that event.
const subscribe = createSubscriber((update) => {
  refresh = update;
  window.addEventListener("focus", update);
  document.addEventListener("visibilitychange", update);
  let live = true;
  let status: PermissionStatus | undefined;
  navigator.permissions
    ?.query({ name: "notifications" })
    .then((result) => {
      if (!live) return;
      status = result;
      status.addEventListener("change", update);
      update();
    })
    .catch(() => {
      // Browsers without the notification permission query still report it on focus.
    });
  return () => {
    live = false;
    window.removeEventListener("focus", update);
    document.removeEventListener("visibilitychange", update);
    status?.removeEventListener("change", update);
    refresh = () => {};
  };
});

/** The browser's live notification permission, or null if unsupported. */
export function notificationPermission(): NotificationPermission | null {
  if (!canNotify()) return null;
  subscribe();
  return Notification.permission;
}

/** Asks the browser for permission and refreshes the settings that show it. */
export async function requestNotificationPermission() {
  const result = await Notification.requestPermission();
  refresh();
  return result;
}
