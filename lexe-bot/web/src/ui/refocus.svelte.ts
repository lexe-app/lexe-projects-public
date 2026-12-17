import { tick, untrack } from "svelte";

/**
 * For a form that hides while the core works on what it sent, which takes
 * focus with it: once the work ends, focuses what the core's error is about,
 * the form's first field marked invalid, else its alert. Call as a component
 * starts.
 */
export function refocusAfterWork(
  working: () => boolean,
  form: () => HTMLFormElement | undefined,
) {
  let worked = false;
  $effect(() => {
    if (working()) {
      worked = true;
    } else if (worked) {
      worked = false;
      const error = '[aria-invalid="true"], [role="alert"]';
      form()?.querySelector<HTMLElement>(error)?.focus();
    }
  });
}

/**
 * Keeps focus on the page as what held it goes: if focus was on an element
 * `holds` before `watch` changed, and the change took it away, it goes to
 * `target`, if any. Call as a component starts.
 */
export function keepFocus(
  holds: (focused: Element) => boolean,
  watch: () => unknown,
  target: () => HTMLElement | null | undefined,
) {
  let held = false;
  /** The component is mounted, as a focus put off till the next tick needs. */
  let live = true;
  $effect(() => () => {
    live = false;
  });
  $effect.pre(() => {
    watch();
    const focused = document.activeElement;
    held =
      !!focused && focused !== document.body && untrack(() => holds(focused));
  });
  $effect(() => {
    watch();
    if (!held) return;
    held = false;
    // Once the elements bound in the change are.
    tick().then(() => {
      if (!live) return;
      const focused = document.activeElement;
      if (!focused || focused === document.body) untrack(target)?.focus();
    });
  });
}
