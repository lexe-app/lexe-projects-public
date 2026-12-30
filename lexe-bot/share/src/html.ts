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

export function htmlPreview(source: string): HTMLIFrameElement {
  // Template contents are inert, including during parsing. No source node
  // crosses into the live document or the serialized preview.
  const sourceTemplate = document.createElement("template");
  sourceTemplate.innerHTML = source;
  const preview = document.createElement("template");
  copyChildren(sourceTemplate.content, preview.content);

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

function copyChildren(source: Node, destination: Node) {
  for (const node of source.childNodes) {
    if (node instanceof Text) {
      destination.appendChild(document.createTextNode(node.data));
      continue;
    }
    if (!(node instanceof Element) || node.namespaceURI !== htmlNamespace) {
      continue;
    }

    const tag = node.localName;
    if (unwrap.has(tag)) {
      copyChildren(node, destination);
    } else if (tags.has(tag)) {
      const element = document.createElement(tag);
      const dir = node.getAttribute("dir");
      if (dir === "auto" || dir === "ltr" || dir === "rtl") element.dir = dir;
      destination.appendChild(element);
      copyChildren(node, element);
    }
  }
}
