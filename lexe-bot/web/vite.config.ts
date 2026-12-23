import { copyFileSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { loadEnv, type Plugin, searchForWorkspaceRoot } from "vite";
import { defineConfig } from "vitest/config";
import { appName } from "./src/lib/deployment.ts";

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
 * The page frame's copy of the kit (public/frame.html), served and built as
 * frame/chart.js and frame/deck.js from the kit's own files, so that no
 * second copy can drift from them.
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
    plugins: [svelte(), deployment(env.VITE_LEXE_BOT_CLIENT), frameKit()],
    build: {
      outDir: "out",
      // No asset becomes a `data:` URL, which the backend's content security
      // policy refuses for fonts: each is a file of this origin.
      assetsInlineLimit: 0,
    },
    server: {
      // The kit's folder too, whose scripts the frame's tests import.
      fs: { allow: [searchForWorkspaceRoot(process.cwd()), KIT] },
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
