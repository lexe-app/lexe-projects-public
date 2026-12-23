import { readFileSync } from "node:fs";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

// Embed the release log policy the site uses to verify hosts. Nix sets
// LEXE_CLOUD_LOG_POLICY for each environment. The default is staging.
const logPolicy = readFileSync(
  process.env.LEXE_CLOUD_LOG_POLICY ??
    "../nix/hosts/staging-log-policy.json",
  "utf8",
);
// Link to the source from /transparency when Nix supplies a public URL.
const sourceUrl = process.env.LEXE_CLOUD_SOURCE_URL || null;
// Render the landing page without an API call using the control plane's
// default prices.
const prices = readFileSync("prices.json", "utf8");

export default defineConfig({
  plugins: [svelte()],
  define: {
    __LOG_POLICY__: JSON.stringify(JSON.parse(logPolicy)),
    __PRICES__: JSON.stringify(JSON.parse(prices)),
    __SOURCE_URL__: JSON.stringify(sourceUrl),
  },
  build: { outDir: "out" },
  server: {
    // Proxy API calls, the desktop WebSocket and the fake mailer's inbox
    // to the backend's default address (LEXE_CLOUD_LISTEN_ADDR).
    proxy: {
      "/api": { target: "http://127.0.0.1:3100", ws: true },
      "/fake": "http://127.0.0.1:3100",
    },
  },
  test: { include: ["src/**/*.test.ts"] },
});
