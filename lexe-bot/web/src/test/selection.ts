/**
 * Queues happy-dom's selectionchange, as a browser does, where happy-dom
 * fires it within the call that changes the selection. CodeMirror sets the
 * selection as it updates, and would read it back mid-update.
 */

const changes = [
  "addRange",
  "collapse",
  "collapseToEnd",
  "collapseToStart",
  "empty",
  "extend",
  "removeAllRanges",
  "removeRange",
  "selectAllChildren",
  "setBaseAndExtent",
  "setPosition",
] as const;

if (typeof Selection !== "undefined") {
  let changing = 0;
  for (const name of changes) {
    const change = Selection.prototype[name] as (...args: unknown[]) => void;
    Selection.prototype[name] = function (this: Selection, ...args: unknown[]) {
      changing++;
      try {
        return change.apply(this, args);
      } finally {
        changing--;
      }
    } as never;
  }
  // The page's own document, whose class isn't the window's `Document`.
  const dispatch = document.dispatchEvent.bind(document);
  document.dispatchEvent = (event: Event) => {
    if (!changing || event.type !== "selectionchange") return dispatch(event);
    queueMicrotask(() => dispatch(event));
    return true;
  };
}
