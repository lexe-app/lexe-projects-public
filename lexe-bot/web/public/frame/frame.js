// The page frame's own script, which shows a page the agent made without
// running any of the page's scripts. The web client posts the page's text
// once. This parses the text into a document that runs nothing, removes what
// must not get in, and moves the nodes it checked into the frame's document,
// never writing them out as text again. The documents kit's scripts, which
// load before this one, then draw the page's charts and run its deck. This
// tells the client of a link clicked, of Escape, and of how many of the
// page's scripts it removed.
"use strict";

(() => {
  // Once the page is in, its markup can stand in for a name on a document, a
  // form or the window, so an element named `body` becomes `document.body`.
  // So every global and every method used on a node is taken here, before
  // the page's first node exists, and each method is called from its
  // prototype. An event's fields can't be shadowed, so they are read as is.
  const uncurry = (f) => Function.prototype.call.bind(f);
  const method = (proto, name) => uncurry(proto[name]);
  const get = Reflect.get;
  const getter = (proto, name) => (node) => get(proto, name, node);

  const N = Node.prototype;
  const E = Element.prototype;
  const D = Document.prototype;
  const appendChild = method(N, "appendChild");
  const firstChild = getter(N, "firstChild");
  const insertBefore = method(N, "insertBefore");
  const parentNode = getter(N, "parentNode");
  const attributes = getter(E, "attributes");
  const closest = method(E, "closest");
  const findIn = method(E, "querySelectorAll");
  const getAttribute = method(E, "getAttribute");
  const getAttributeNS = method(E, "getAttributeNS");
  const hasAttribute = method(E, "hasAttribute");
  const localName = getter(E, "localName");
  const namespaceURI = getter(E, "namespaceURI");
  const remove = method(E, "remove");
  const removeAttribute = method(E, "removeAttribute");
  const removeAttributeNode = method(E, "removeAttributeNode");
  const removeAttributeNS = method(E, "removeAttributeNS");
  const setAttribute = method(E, "setAttribute");
  const setAttributeNode = method(E, "setAttributeNode");
  const body = getter(D, "body");
  const findAll = method(D, "querySelectorAll");
  const head = getter(D, "head");
  const root = getter(D, "documentElement");
  const parse = method(DOMParser.prototype, "parseFromString");
  const listen = window.addEventListener.bind(window);
  const replaceUrl = location.replace.bind(location);
  const unlisten = window.removeEventListener.bind(window);
  const Parser = DOMParser;
  const ElementType = Element;

  const client = window.parent;
  const frameHead = head(document);
  const frameBody = body(document);
  const drawCharts = kit("HouseChart", "draw");
  const startDeck = kit("HouseDeck", "start");

  const HTML = "http://www.w3.org/1999/xhtml";
  const MATHML = "http://www.w3.org/1998/Math/MathML";
  const XLINK = "http://www.w3.org/1999/xlink";
  /** What may fetch, navigate or hold a document, removed with its content. */
  const REMOVED =
    "link, meta[http-equiv], base, iframe, frame, frameset, fencedframe, " +
    "object, embed, template";
  /**
   * Attributes removed from every element: event handlers, `ping`, which
   * reports a click, `attributionsrc`, which reports a view, and `data-href`,
   * which only this script sets.
   */
  const DROPPED = /^(?:on.*|ping|attributionsrc|data-href)$/i;

  const tell = (message) => client.postMessage(message, "*");

  /**
   * The function `name` of the kit's global `object`, or null where the kit's
   * script failed to load.
   */
  function kit(object, name) {
    const found = globalThis[object];
    const f = found?.[name];
    return typeof f === "function" ? f.bind(found) : null;
  }

  /** Shows the page whose markup is `text`. */
  function show(text) {
    const page = parse(new Parser(), text, "text/html");
    const scripts = clean(page);

    for (const style of findIn(head(page), "style")) {
      appendChild(frameHead, style);
    }
    moveAttributes(root(page), root(document));
    const from = body(page);
    if (from) {
      moveAttributes(from, frameBody);
      while (firstChild(from)) appendChild(frameBody, firstChild(from));
    }

    // A chart or a deck that fails leaves the rest of the page shown.
    for (const run of [drawCharts, startDeck]) {
      try {
        run?.(frameBody);
      } catch {}
    }
    tell({ kind: "scripts", count: scripts });
  }

  /**
   * Removes from `page` what must not get in. Returns how many of the page's
   * own scripts it removed, which leaves out the kit's (`data-kit`).
   */
  function clean(page) {
    let scripts = 0;
    for (const script of findAll(page, "script")) {
      // A JSON data block never runs, and holds a chart's or a deck's data.
      const type = (getAttribute(script, "type") ?? "").trim().toLowerCase();
      if (type === "application/json") {
        removeAttribute(script, "src");
        continue;
      }
      if (!hasAttribute(script, "data-kit")) scripts += 1;
      remove(script);
    }
    for (const element of findAll(page, REMOVED)) remove(element);
    // A form's fields stay, and send nothing without the form. A form can
    // hold more children than a call takes arguments, so they move one by
    // one.
    for (const form of findAll(page, "form")) {
      const parent = parentNode(form);
      while (firstChild(form)) insertBefore(parent, firstChild(form), form);
      remove(form);
    }

    for (const element of findAll(page, "*")) {
      for (const { name } of Array.from(attributes(element))) {
        if (DROPPED.test(name)) removeAttribute(element, name);
      }
      // An SVG animation could set a link's address after it moved, or a
      // handler.
      const tag = localName(element);
      if (tag === "animate" || tag === "set") {
        const animated = getAttribute(element, "attributeName") ?? "";
        if (/href|^\s*on/i.test(animated)) remove(element);
      } else if (
        tag === "a" ||
        tag === "area" ||
        namespaceURI(element) === MATHML
      ) {
        unlink(element);
      }
    }
    return scripts;
  }

  /**
   * Moves the address of link `element` to `data-href`, so that no click
   * makes the browser connect. A `<use>` can draw an SVG link again, and a
   * click on the copy can't be traced to the link, so the browser would
   * follow the copy's address. A MathML element is a link only in Firefox.
   * So only an HTML link to a place in the page keeps its `href`.
   */
  function unlink(element) {
    removeAttribute(element, "target");
    removeAttribute(element, "download");
    // SVG's `xlink:href` is an older `href`, which wins over it.
    const address =
      getAttribute(element, "href") ?? getAttributeNS(element, XLINK, "href");
    removeAttributeNS(element, XLINK, "href");
    if (address === null) return;
    if (address.startsWith("#") && namespaceURI(element) === HTML) {
      setAttribute(element, "href", address);
      return;
    }
    removeAttribute(element, "href");
    setAttribute(element, "data-href", address);
    setAttribute(element, "role", "link");
    if (!hasAttribute(element, "tabindex"))
      setAttribute(element, "tabindex", "0");
  }

  /** Moves every attribute of element `from` to element `to`. */
  function moveAttributes(from, to) {
    for (const attribute of Array.from(attributes(from))) {
      setAttributeNode(to, removeAttributeNode(from, attribute));
    }
  }

  /**
   * Follows a link to `address`. The browser's own move to a place in the
   * page adds an entry to the tab's history above the viewer's, and Back or
   * Close then undoes only the move. So a move here replaces the frame's
   * entry. Any other address is the client's to follow.
   */
  function follow(address) {
    if (address.startsWith("#")) replaceUrl(address);
    else tell({ kind: "link", url: address });
  }

  listen(
    "click",
    (e) => {
      const at = e.target;
      const link =
        at instanceof ElementType ? closest(at, "a, area, [data-href]") : null;
      if (!link) return;
      e.preventDefault();
      const address =
        getAttribute(link, "data-href") ?? getAttribute(link, "href");
      if (address !== null) follow(address);
    },
    true,
  );
  listen("keydown", (e) => {
    if (e.defaultPrevented) return;
    if (e.key === "Escape") {
      tell({ kind: "escape" });
    } else if (e.key === "Enter" && e.target instanceof ElementType) {
      const address = getAttribute(e.target, "data-href");
      if (address === null) return;
      e.preventDefault();
      follow(address);
    }
  });

  // Takes one message, the page, from the client alone.
  const take = (e) => {
    if (e.source !== client) return;
    unlisten("message", take);
    if (typeof e.data === "string") show(e.data);
  };
  listen("message", take);
  tell({ kind: "ready" });
})();
