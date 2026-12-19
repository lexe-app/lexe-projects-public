import { copyFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { loadEnv, type Plugin } from "vite";
import { defineConfig } from "vitest/config";

// In a dev stack, lexe.bot's backend, whose API the page reaches at its own
// origin, as it does when the backend serves it. The dev stack sets it.
const backend = process.env.LEXE_BOT_DEV_BACKEND;

const CLIENTS = ["fake", "dev", "staging", "prod"];

/**
 * A build runs the client its environment names (src/lib/client.ts), and
 * fails without one, so that no deployment runs the fake by default.
 */
function checkClient(env: Record<string, string>) {
  const client = env.VITE_LEXE_BOT_CLIENT;
  if (!CLIENTS.includes(client)) {
    const clients = CLIENTS.join(", ");
    throw new Error(
      `VITE_LEXE_BOT_CLIENT must name this build's client: ${clients}`,
    );
  }
  if (client === "dev" && !env.VITE_LEXE_BOT_CLOUD_URL) {
    throw new Error("A dev client's build needs VITE_LEXE_BOT_CLOUD_URL");
  }
}

/**
 * A staging build's icons: public-staging/'s files over public/'s, so that a
 * staging tab, and the icon a wallet shows for it, stand apart from prod's.
 */
function stagingIcons(client: string): Plugin {
  return {
    name: "staging-icons",
    apply: "build",
    writeBundle({ dir }) {
      if (client !== "staging" || !dir) return;
      for (const file of readdirSync("public-staging")) {
        copyFileSync(join("public-staging", file), join(dir, file));
      }
    },
  };
}

export default defineConfig(({ command, mode }) => {
  const env = loadEnv(mode, process.cwd(), "VITE_LEXE_BOT_");
  if (command === "build") checkClient(env);
  return {
    plugins: [svelte(), stagingIcons(env.VITE_LEXE_BOT_CLIENT)],
    build: {
      outDir: "out",
      // No asset becomes a `data:` URL, which the backend's content security
      // policy refuses for fonts: each is a file of this origin.
      assetsInlineLimit: 0,
    },
    server: {
      // The API, and the page a connect flow's return redirects to.
      proxy: backend
        ? { "/v1": { target: backend, ws: true }, "/open": backend }
        : undefined,
    },
    // Tests mount components as a browser does, not as a server renders.
    resolve: process.env.VITEST ? { conditions: ["browser"] } : undefined,
    test: {
      include: ["src/**/*.test.ts"],
      setupFiles: ["src/test/language.ts"],
    },
  };
});
