import { defineConfig } from "vite";
import headers from "./headers.json" with { type: "json" };

export default defineConfig({
  build: { outDir: "out", modulePreload: { polyfill: false } },
  plugins: [
    {
      name: "share-headers",
      transformIndexHtml: {
        order: "pre",
        handler(html) {
          const policy = headers["Content-Security-Policy"].replace(
            /; frame-ancestors [^;]+/,
            "",
          );
          return html.replace("%SHARE_CSP%", policy);
        },
      },
      generateBundle() {
        this.emitFile({
          type: "asset",
          fileName: "headers.json",
          source: JSON.stringify(headers, null, 2),
        });
      },
    },
  ],
});
