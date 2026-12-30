import "../../web/theme/tokens.css";
import "./style.css";
import { htmlPreview } from "./html.ts";
import { markdownPreview } from "./markdown.ts";
import {
  openShare,
  parseLink,
  readSealed,
  type ShareDocument,
} from "./share.ts";

const status = document.querySelector<HTMLParagraphElement>("#status")!;
const opened = document.querySelector<HTMLDivElement>("#opened")!;
const report = document.querySelector<HTMLButtonElement>("#report")!;
const dialog = document.querySelector<HTMLDialogElement>("#confirm")!;
const reportStatus =
  document.querySelector<HTMLParagraphElement>("#report-status")!;

const privateRequest = {
  cache: "no-store",
  credentials: "omit",
  mode: "same-origin",
  redirect: "error",
  referrerPolicy: "no-referrer",
} as const;

const imageTypes = new Set([
  "image/avif",
  "image/gif",
  "image/jpeg",
  "image/png",
  "image/svg+xml",
  "image/webp",
]);

const text = new TextDecoder();
const readingError = "This shared document could not be opened.";

void show();

async function show() {
  const link = parseLink(location.href.slice(location.origin.length));
  if (!link) {
    status.textContent = readingError;
    return;
  }

  const path = `/api/shares/${link.id}`;
  try {
    const response = await fetch(path, privateRequest);
    if (response.status === 404 || response.status === 410) {
      status.textContent = "This page is no longer shared.";
      return;
    }
    if (!response.ok) throw new Error("Could not fetch share");

    const doc = await openShare(link.key, await readSealed(response));
    render(doc);
    setupReport(path, link);
    status.textContent = "";
    status.hidden = true;
    opened.hidden = false;
  } catch {
    status.textContent = readingError;
  }
}

function render(doc: ShareDocument) {
  const mediaType = doc.mediaType.split(";", 1)[0].trim().toLowerCase();
  const pdf = mediaType === "application/pdf";
  const preview = document.querySelector<HTMLElement>("#preview")!;
  preview.append(renderPreview(doc, mediaType));

  const actions = document.querySelector("#file-actions")!;
  if (
    pdf &&
    navigator.pdfViewerEnabled &&
    text.decode(doc.data.subarray(0, 5)) === "%PDF-"
  ) {
    const open = document.createElement("a");
    open.href = objectUrl(doc.data, "application/pdf");
    open.textContent = "Open PDF";
    open.target = "_blank";
    open.rel = "noopener noreferrer";
    actions.append(open);
  }
  const download = document.createElement("a");
  download.href = objectUrl(doc.data, "application/octet-stream");
  download.download = safeFileName(doc.fileName);
  download.textContent = "Download";
  actions.append(download);

  document.querySelector("#title")!.textContent =
    doc.title || doc.fileName || "Shared document";
  document.querySelector("#filename")!.textContent = doc.fileName;
}

function renderPreview(doc: ShareDocument, mediaType: string): Node {
  if (mediaType === "text/markdown" || mediaType === "text/x-markdown") {
    return markdownPreview(text.decode(doc.data));
  }
  if (mediaType === "text/html") return htmlPreview(text.decode(doc.data));
  if (mediaType === "text/plain") {
    const pre = document.createElement("pre");
    pre.className = "plain-text";
    pre.dir = "auto";
    pre.textContent = text.decode(doc.data);
    return pre;
  }
  if (imageTypes.has(mediaType)) {
    const image = document.createElement("img");
    image.alt = doc.title || doc.fileName || "Shared image";
    image.src = objectUrl(doc.data, mediaType);
    return image;
  }

  const description = document.createElement("p");
  description.className = "file-details";
  description.textContent = `${new Intl.NumberFormat().format(doc.data.length)} bytes`;
  return description;
}

function objectUrl(data: Uint8Array<ArrayBuffer>, type: string) {
  // The URLs must survive repeated clicks and back/forward cache restores.
  // The browser releases them when this document is discarded.
  return URL.createObjectURL(new Blob([data], { type }));
}

function safeFileName(name: string) {
  const sanitized = Array.from(name.slice(0, 240), (char) => {
    const control = char.charCodeAt(0) < 32 || char === "\x7f";
    return control || /[<>:"/\\|?*\u202a-\u202e\u2066-\u2069]/.test(char)
      ? "_"
      : char;
  }).join("");
  const bytes = new Uint8Array(240);
  const { written } = new TextEncoder().encodeInto(sanitized, bytes);
  const trimmed = text
    .decode(bytes.subarray(0, written))
    .replace(/^[.\s]+|[.\s]+$/g, "");
  if (!trimmed) return "download";
  if (/^(?:aux|con|nul|prn|com[1-9¹²³]|lpt[1-9¹²³]) *(?:\.|$)/i.test(trimmed)) {
    return `_${trimmed}`;
  }
  return trimmed;
}

function setupReport(path: string, link: { id: string; key: string }) {
  const cancel = document.querySelector<HTMLButtonElement>("#cancel")!;
  const send = document.querySelector<HTMLButtonElement>("#send")!;
  report.addEventListener("click", () => {
    dialog.showModal();
    cancel.focus();
  });
  cancel.addEventListener("click", () => dialog.close());
  send.addEventListener("click", async () => {
    if (!dialog.open) return;
    dialog.close();
    report.disabled = true;
    reportStatus.textContent = "Sending report…";
    try {
      const response = await fetch(`${path}/report`, {
        ...privateRequest,
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(link),
      });
      if (!response.ok) throw new Error("Could not send report");
      reportStatus.textContent = "Report sent.";
    } catch {
      reportStatus.textContent = "The report could not be sent. Try again.";
      report.disabled = false;
    }
  });
}
