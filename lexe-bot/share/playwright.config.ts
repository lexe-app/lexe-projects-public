import { defineConfig } from "playwright/test";

export default defineConfig({
  testDir: "tests",
  timeout: 45_000,
  expect: { timeout: 12_000 },
  use: { headless: true, serviceWorkers: "block" },
  projects: [
    { name: "chromium", use: { browserName: "chromium", channel: "chromium" } },
    { name: "webkit", use: { browserName: "webkit" } },
  ],
});
