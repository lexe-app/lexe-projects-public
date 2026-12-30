import { Marked } from "marked";

const markdown = new Marked({
  renderer: {
    html({ text }) {
      return escapeHtml(text);
    },
    image({ tokens }) {
      return escapeHtml(
        this.parser.parseInline(tokens, this.parser.textRenderer),
      );
    },
    link({ href, tokens }) {
      const label = this.parser.parseInline(tokens);
      if (!/^https?:\/\//i.test(href)) return label;

      const url = URL.parse(href);
      if (!url || (url.protocol !== "https:" && url.protocol !== "http:")) {
        return label;
      }
      return `<a href="${escapeHtml(url.href)}" target="_blank" rel="noopener noreferrer">${label}</a>`;
    },
  },
});

export function markdownPreview(source: string) {
  const preview = document.createElement("template");
  preview.innerHTML = markdown.parse(source, { async: false });
  return preview.content;
}

function escapeHtml(text: string) {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}
