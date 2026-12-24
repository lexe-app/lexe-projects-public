/**
 * Mounting a component in a test, in happy-dom, to read what it shows and
 * use its controls as a person would.
 */

import { type Component, flushSync, mount, unmount } from "svelte";
import { afterEach } from "vitest";
import { inShown, shownText } from "./shown";

const mounted: Record<string, unknown>[] = [];

afterEach(() => {
  for (const app of mounted.splice(0)) unmount(app);
  document.body.replaceChildren();
});

/**
 * Mounts `component` with `props`, which `set` changes; the page it shows,
 * and its controls, none of them hidden.
 */
export function render<Props extends Record<string, unknown>>(
  component: Component<Props>,
  initial: Props,
) {
  const props = $state(initial);
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(component, { target, props });
  mounted.push(app);
  flushSync();
  const set = (change: Partial<Props>) => {
    Object.assign(props, change);
    flushSync();
  };
  const words = (e: Element) => shownText(e).replace(/\s+/g, " ").trim();
  const text = () => words(target);
  /** Each paragraph's words, in order. */
  const lines = () =>
    [...target.querySelectorAll("p")].filter(inShown).map(words);
  /** The button or link named `name`, which the test fails without. */
  const control = (name: string) => {
    const all = target.querySelectorAll<HTMLElement>("button, a");
    const found = [...all]
      .filter(inShown)
      .find((e) => e.textContent?.trim() === name);
    if (!found) throw new Error(`No control named ${name}: ${text()}`);
    return found;
  };
  const click = (name: string) => {
    control(name).click();
    flushSync();
  };
  /** Types `value` into the field `selector` names, as a person would. */
  const fill = (selector: string, value: string) => {
    const fields = target.querySelectorAll<HTMLInputElement>(selector);
    const field = [...fields].find(inShown);
    if (!field) throw new Error(`No field ${selector}: ${text()}`);
    field.value = value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  /** Sends the form that shows. */
  const submit = () => {
    const forms = target.querySelectorAll<HTMLFormElement>("form");
    [...forms].find(inShown)?.requestSubmit();
    flushSync();
  };
  /** Unmounts the component, as leaving its page does. */
  const leave = () => {
    mounted.splice(mounted.indexOf(app), 1);
    unmount(app);
    flushSync();
  };
  return { target, text, lines, control, click, fill, submit, set, leave };
}
