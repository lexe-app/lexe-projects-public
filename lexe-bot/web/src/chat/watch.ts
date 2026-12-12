import { mount, unmount } from "svelte";
import LiveView from "./LiveView.svelte";

/** Closes the live view that is open, if one is. */
let closeOpen: (() => void) | null = null;

/**
 * Opens the live view of chat `chat`'s tab on home `home` over the page,
 * taking the tab's control once it shows if `control`. One view opens at a
 * time, so another closes this one.
 */
export function openLiveView(
  chat: string,
  home: string,
  control: boolean,
): void {
  closeOpen?.();
  const close = () => {
    if (closeOpen !== close) return;
    closeOpen = null;
    unmount(view);
  };
  const view = mount(LiveView, {
    target: document.body,
    props: { chat, home, control, onclose: close },
  });
  closeOpen = close;
}
