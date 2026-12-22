/* House deck: shows a page's .slide elements one at a time. The footer's buttons, the arrows, Page Up and
 * Down, Space (Shift+Space back), Home and End move; #3 in the address opens slide 3. Where the address
 * can't be read or set, as in a frame, the slide shown is known here alone.
 * The page's deck starts as the page loads; HouseDeck.start(root) starts one of the slides under root that
 * no deck shows yet. */
(() => {
  // Loaded already, as by a page and by what shows it; an element the page names HouseDeck is no load.
  if (Object.getOwnPropertyDescriptor(globalThis, "HouseDeck")?.configurable === false) return;

  // The members of the document and its elements as their prototypes define them: a page's element stands
  // in for one read off the document, as <img name="body"> does for document.body, and a form's field for
  // one of its form's, but not for these.
  const { apply, getOwnPropertyDescriptor, getPrototypeOf } = Reflect;
  function builtin(node, name) {
    for (let p = getPrototypeOf(node); p; p = getPrototypeOf(p)) {
      const found = getOwnPropertyDescriptor(p, name);
      if (found) return found;
    }
  }
  const read = (node, name) => apply(builtin(node, name).get, node, []);
  const write = (node, name, value) => apply(builtin(node, name).set, node, [value]);
  const call = (node, name, ...args) => apply(builtin(node, name).value, node, args);
  // Listens as EventTarget defines it, for the window too, whose addEventListener is inherited from below
  // the prototype that holds its named elements.
  const listen = EventTarget.prototype.addEventListener;
  const on = (target, type, fn) => apply(listen, target, [type, fn]);

  // The slides a deck shows already.
  const owned = new WeakSet();

  function start(root = document) {
    const slides = [...call(root, "querySelectorAll", ".slide")].filter((s) => !owned.has(s));
    if (!slides.length) return;
    for (const s of slides) {
      owned.add(s);
      read(s, "classList").remove("on");
    }
    const find = (selector) => call(root, "querySelector", selector);
    const bar = find(".deck-bar"), count = find(".deck-count"), back = find(".deck-back"), ahead = find(".deck-next");

    let i = -1;
    function show(n) {
      const next = Math.max(0, Math.min(slides.length - 1, n));
      if (next === i) return;
      if (i >= 0) read(slides[i], "classList").remove("on");
      read(slides[next], "classList").add("on");
      i = next;
      if (count) write(count, "textContent", `${i + 1} / ${slides.length}`);
      if (bar) read(bar, "style").width = `${((i + 1) / slides.length) * 100}%`;
      try {
        history.replaceState(null, "", `#${i + 1}`);
      } catch {}
    }
    // The slide the address names, from 0, or the first.
    function named() {
      try {
        return parseInt(location.hash.slice(1), 10) - 1 || 0;
      } catch {
        return 0;
      }
    }

    on(globalThis, "keydown", (e) => {
      // Left to the browser: shortcuts, and Space or Enter on a button or link.
      const pressed = /^( |Enter)$/.test(e.key) && e.target instanceof Element && call(e.target, "closest", "a, button");
      if (e.ctrlKey || e.altKey || e.metaKey || pressed) return;
      if (e.key === " ") show(e.shiftKey ? i - 1 : i + 1);
      else if (["ArrowRight", "ArrowDown", "PageDown"].includes(e.key)) show(i + 1);
      else if (["ArrowLeft", "ArrowUp", "PageUp"].includes(e.key)) show(i - 1);
      else if (e.key === "Home") show(0);
      else if (e.key === "End") show(slides.length - 1);
      else return;
      e.preventDefault();
    });
    if (back) on(back, "click", () => show(i - 1));
    if (ahead) on(ahead, "click", () => show(i + 1));
    on(globalThis, "hashchange", () => show(named()));
    show(named());
  }

  // Fixed with every attribute given: a property a named element made keeps any attribute left out.
  const fixed = { configurable: false, enumerable: false, writable: false };
  Object.defineProperty(globalThis, "HouseDeck", { ...fixed, value: Object.freeze({ start }) });
  if (read(document, "readyState") === "loading") on(document, "DOMContentLoaded", () => start());
  else start();
})();
