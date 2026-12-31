import {
  defaultTreeAdapter,
  type DefaultTreeAdapterTypes,
  parseFragment,
} from "parse5";

// The signed-in page frame runs its own viewer kit. Shares have no frame
// scripts or messaging and rebuild only markup with no network behavior.
const htmlNamespace = "http://www.w3.org/1999/xhtml";
const tags = new Set(
  (
    "abbr address article b bdi bdo blockquote br caption cite code dd del " +
    "details dfn div dl dt em figcaption figure footer h1 h2 h3 h4 h5 h6 " +
    "header hr i ins kbd li main mark ol p pre q rp rt ruby s samp section " +
    "small span strong sub summary sup table tbody td tfoot th thead time tr u ul var wbr"
  ).split(" "),
);
const unwrap = new Set(["a", "form", "nav"]);

// Leaves room for html and body below WebKit's 512-level render limit.
const maxPreviewDepth = 500;

export function htmlPreview(source: string): HTMLIFrameElement {
  // Parse an inert tree outside the DOM. WebKit's fragment parser takes
  // quadratic time on wide forms.
  const fragment = parseFragment(source);
  const preview = document.createElement("template");
  copyChildren(fragment, preview.content);

  const frame = document.createElement("iframe");
  frame.title = "HTML document preview";
  frame.setAttribute("sandbox", "");
  frame.referrerPolicy = "no-referrer";
  frame.srcdoc =
    '<!doctype html><meta charset="utf-8">' +
    '<meta name="color-scheme" content="light dark">' +
    '<meta name="referrer" content="no-referrer">' +
    "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; base-uri 'none'; form-action 'none'\">" +
    preview.innerHTML;
  return frame;
}

function copyChildren(
  source: DefaultTreeAdapterTypes.ParentNode,
  destination: Node,
) {
  // The parsed tree can be deeper than a browser's native HTML tree.
  const stack = [{ source, destination, depth: 0, index: 0 }];
  while (stack.length > 0) {
    const parent = stack[stack.length - 1];
    const node = parent.source.childNodes[parent.index++];
    if (!node) {
      stack.pop();
      continue;
    }
    if (defaultTreeAdapter.isTextNode(node)) {
      parent.destination.appendChild(document.createTextNode(node.value));
      continue;
    }
    if (
      !defaultTreeAdapter.isElementNode(node) ||
      node.namespaceURI !== htmlNamespace
    ) {
      continue;
    }

    const tag = node.tagName;
    let { depth, destination } = parent;
    if (!unwrap.has(tag)) {
      if (!tags.has(tag)) continue;

      const element = document.createElement(tag);
      const dir = node.attrs.find(({ name }) => name === "dir")?.value;
      if (dir === "auto" || dir === "ltr" || dir === "rtl") element.dir = dir;
      const container =
        depth === maxPreviewDepth ? destination.parentNode! : destination;
      container.appendChild(element);
      destination = element;
      depth = Math.min(depth + 1, maxPreviewDepth);
    }
    stack.push({ source: node, destination, depth, index: 0 });
  }
}
