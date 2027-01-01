import { copyFileSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { loadEnv, type Plugin, searchForWorkspaceRoot } from "vite";
import { defineConfig } from "vitest/config";
import { demoTapes } from "./demo.ts";
import { appName } from "./src/lib/deployment.ts";

// In a dev stack, lexe.bot's backend, whose API the page reaches at its own
// origin, as it does when the backend serves it. The dev stack sets it.
const backend = process.env.LEXE_BOT_DEV_BACKEND;

const CLIENTS = ["fake", "demo", "dev", "staging", "prod"];

/**
 * Require an explicit client for every build so a deployment never runs
 * the fake client by default.
 */
function checkClient(env: Record<string, string>) {
  const client = env.VITE_LEXE_BOT_CLIENT;
  if (!CLIENTS.includes(client)) {
    const clients = CLIENTS.join(", ");
    throw new Error(
      `To build the web client, set VITE_LEXE_BOT_CLIENT to one of ${clients}.`,
    );
  }
  if (client === "dev" && !env.VITE_LEXE_BOT_CLOUD_URL) {
    throw new Error("Set VITE_LEXE_BOT_CLOUD_URL for dev builds.");
  }
}

/** Match the initial tab title and icons to the client before it mounts. */
function deployment(client: string | undefined): Plugin {
  return {
    name: "deployment",
    transformIndexHtml(html) {
      return html.replace(
        "<title>lexe.bot</title>",
        `<title>${appName(client)}</title>`,
      );
    },
    writeBundle({ dir }) {
      if (client !== "staging" || !dir) return;
      for (const file of readdirSync("public-staging")) {
        copyFileSync(join("public-staging", file), join(dir, file));
      }
    },
  };
}

/** The documents kit, which lexebot writes to the agent's computer. */
const KIT = "../lexebot/src/skills/documents";

/**
 * Serve and bundle the kit's chart.js and deck.js under frame/ so
 * public/frame.html always uses the same scripts as the documents.
 */
function frameKit(): Plugin {
  const scripts = ["chart.js", "deck.js"];
  const read = (file: string) => readFileSync(join(KIT, file));
  return {
    name: "frame-kit",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const file = scripts.find((name) => req.url === `/frame/${name}`);
        if (!file) return next();
        res.setHeader("Content-Type", "text/javascript");
        res.end(read(file));
      });
    },
    generateBundle() {
      for (const file of scripts) {
        const fileName = `frame/${file}`;
        this.emitFile({ type: "asset", fileName, source: read(file) });
      }
    },
  };
}

export default defineConfig(({ command, mode }) => {
  const env = loadEnv(mode, process.cwd(), "VITE_LEXE_BOT_");
  if (command === "build") checkClient(env);
  return {
    plugins: [
      svelte(),
      deployment(env.VITE_LEXE_BOT_CLIENT),
      frameKit(),
      !process.env.VITEST &&
        demoTapes(command === "build", env.VITE_LEXE_BOT_CLIENT),
    ],
    build: {
      outDir: "out",
      // Keep assets as separate files. The backend's content security
      // policy blocks data: URLs for fonts.
      assetsInlineLimit: 0,
    },
    server: {
      // Frame tests import scripts from the kit directory.
      fs: { allow: [searchForWorkspaceRoot(process.cwd()), KIT] },
      // Proxy API calls and the redirect back from connecting an account.
      proxy: backend
        ? { "/v1": { target: backend, ws: true }, "/open": backend }
        : undefined,
    },
    // Use the browser version of Svelte so tests can mount components.
    resolve: process.env.VITEST ? { conditions: ["browser"] } : undefined,
    test: {
      // Cold app imports and fake startup need room on a busy machine.
      testTimeout: 30_000,
      hookTimeout: 30_000,
      include: ["src/**/*.test.ts", "scripts/demo.test.ts"],
      setupFiles: ["src/test/language.ts", "src/test/selection.ts"],
    },
  };
});
