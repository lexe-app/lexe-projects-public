/** The message list in happy-dom, which gives every element no height. */

import { afterAll, beforeAll } from "vitest";

/**
 * The message list renders only the rows its height fits, so for the tests
 * of the file that calls this, the list's scroller gets one.
 */
export function sizeMessageList() {
  beforeAll(() => {
    Object.defineProperty(HTMLElement.prototype, "clientHeight", {
      configurable: true,
      get() {
        return this.classList.contains("scroller") ? 800 : 0;
      },
    });
  });
  afterAll(() => {
    Reflect.deleteProperty(HTMLElement.prototype, "clientHeight");
  });
}
