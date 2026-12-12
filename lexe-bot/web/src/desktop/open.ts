import { mount, unmount } from "svelte";

/** Closes the desktop view that is open, if one is. */
let closeOpen: (() => void) | null = null;

/**
 * Opens the view of home `home`'s desktop over the page, from `opener`, which
 * the focus goes back to. One view opens at a time, so another closes this
 * one. The view, and noVNC with it, loads as the first opens.
 */
export async function openDesktopView(
  home: string,
  opener: HTMLElement,
): Promise<void> {
  const { default: DesktopView } = await import("./DesktopView.svelte");
  closeOpen?.();
  const close = () => {
    if (closeOpen !== close) return;
    closeOpen = null;
    unmount(view);
  };
  const view = mount(DesktopView, {
    target: document.body,
    props: { home, opener, onclose: close },
  });
  closeOpen = close;
}
