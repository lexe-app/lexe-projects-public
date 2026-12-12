import { readFileSync } from "node:fs";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

// The release log the site trusts hosts by, built into it: the
// environment's `policy.json`, at `LEXE_CLOUD_LOG_POLICY`, as the Nix package
// sets it, or else staging's.
const logPolicy = readFileSync(
  process.env.LEXE_CLOUD_LOG_POLICY ??
    "../nix/hosts/staging-log-policy.json",
  "utf8",
);
// Where the source is published, which `/transparency` links, from
// `LEXE_CLOUD_SOURCE_URL`, which the Nix package sets once it is public; or
// none.
const sourceUrl = process.env.LEXE_CLOUD_SOURCE_URL || null;
// The backend's default prices, for the landing page, prerendered without
// the API.
const prices = readFileSync("../../../lexe-cloud/backend/prices.json", "utf8");

export default defineConfig({
  plugins: [svelte()],
  define: {
    __LOG_POLICY__: JSON.stringify(JSON.parse(logPolicy)),
    __PRICES__: JSON.stringify(JSON.parse(prices)),
    __SOURCE_URL__: JSON.stringify(sourceUrl),
  },
  build: { outDir: "out" },
  server: {
    // The backend's default `LEXE_CLOUD_LISTEN_ADDR`, the desktop's
    // WebSocket, and the fake mailer's kept mail.
    proxy: {
      "/api": { target: "http://127.0.0.1:3100", ws: true },
      "/fake": "http://127.0.0.1:3100",
    },
    // The palette and the favicon come from `www/theme`.
    fs: { allow: [".", "../../../www/theme"] },
  },
  test: { include: ["src/**/*.test.ts"] },
});
