import { createHash } from "node:crypto";
import { existsSync, lstatSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite";

const tapes = "../demo/tapes";
const stories = "../client/src/fake/demo/stories.json";
const localTapes = "../../../tmp/lexe-bot/demo/tapes";

type Story = { slug: string; title: string; chat: string };
type Step = { desktop: string[]; pictures: string | null };

/** Only serve or copy the files the selected finished chats name. A
 * recorder directory can also hold raw tracks and earlier cuts. */
function selected(root: string, { slug, title, chat }: Story) {
  const files = new Map<string, Buffer>();
  if (!lstatSync(join(root, slug)).isDirectory()) {
    throw new Error("Invalid story directory");
  }
  function part(name: string, stem: string, kind: number) {
    if (
      !/^[a-z0-9-]+\.[0-9a-f]{16}\.lbdt$/.test(name) ||
      !lstatSync(join(root, slug, name)).isFile()
    ) {
      throw new Error("Invalid tape file");
    }
    const bytes = readFileSync(join(root, slug, name));
    const hash = createHash("sha256").update(bytes).digest("hex").slice(0, 16);
    // The 9-byte file header is followed by a frame at time 0 of kind 0.
    if (
      name !== `${stem}.${hash}.lbdt` ||
      bytes.length < 18 ||
      bytes.toString("utf8", 0, 4) !== "LBDT" ||
      bytes.readUInt16BE(4) !== 1 ||
      bytes[8] !== kind ||
      bytes.readUIntBE(9, 5) !== 0
    ) {
      throw new Error(`Unexpected tape file ${name}`);
    }
    files.set(`tapes/${slug}/${name}`, bytes);
    const end = 18 + bytes.readUInt32BE(14);
    if (end > bytes.length) throw new Error(`Short tape index in ${name}`);
    return JSON.parse(bytes.toString("utf8", 18, end));
  }
  const index = part(chat, "chat", 1);
  if (index.slug !== slug || index.title !== title || !index.steps.length) {
    throw new Error(`Unexpected story in ${chat}`);
  }
  index.steps.forEach(({ desktop, pictures }: Step, i: number) => {
    const step = i + 1;
    if (desktop.length !== step) throw new Error("Missing connection");
    desktop.forEach((name, k) => {
      const connection = k + 1;
      const track = part(name, `desktop-${connection}-${step}`, 2);
      if (track.step !== step || track.connection !== connection) {
        throw new Error(`Unexpected desktop index in ${name}`);
      }
    });
    if (
      pictures !== null &&
      part(pictures, `pictures-${step}`, 3).step !== step
    ) {
      throw new Error(`Unexpected picture index in ${pictures}`);
    }
  });
  return files;
}

function readStories(path: string): Story[] {
  const input: Story[] = JSON.parse(readFileSync(path, "utf8"));
  const slugs = new Set<string>();
  return input.map(({ slug, title, chat }) => {
    if (
      typeof title !== "string" ||
      typeof slug !== "string" ||
      !/^[a-z0-9][a-z0-9_-]*$/.test(slug) ||
      typeof chat !== "string" ||
      !/^chat\.[0-9a-f]{16}\.lbdt$/.test(chat)
    ) {
      throw new Error("Invalid story");
    }
    if (slugs.has(slug)) throw new Error(`Duplicate story ${slug}`);
    slugs.add(slug);
    return { slug, title, chat };
  });
}

/** Only the demo requests this list. Keep ordinary fake scenarios usable
 * even while the recorder is writing it. */
export function devTapes(root: string) {
  const manifest = join(root, "stories.json");
  let list: Story[] | undefined;
  const files = new Map<string, ReturnType<typeof selected>>();
  return (path: string) => {
    list ??= existsSync(manifest) ? readStories(manifest) : [];
    if (path === "tapes/stories.json") return JSON.stringify(list);
    const slug = path.split("/")[1];
    const story = list.find((entry) => entry.slug === slug);
    if (!story) return;
    let parts = files.get(slug);
    if (!parts) {
      // Publish a story only after all its parts validate. A 404 lets
      // the player skip a broken recording and try the next story.
      try {
        parts = selected(root, story);
      } catch {
        return;
      }
      files.set(slug, parts);
    }
    return parts.get(path);
  };
}

/** Explicit builds validate every selected file before emitting any. */
export function demoTapes(
  build: boolean,
  client: string | undefined,
  local = localTapes,
): Plugin | false {
  const dev = !build && (!client || client === "fake");
  if (client !== "demo" && !dev) return false;
  const preview = process.env.LEXE_BOT_DEMO_LOCAL === "1";
  const manifest = preview ? join(local, "stories.json") : stories;
  const list = build ? readStories(manifest) : [];
  const bundles = list.map((story) => selected(preview ? local : tapes, story));
  return {
    name: "demo-tapes",
    config() {
      // Even a build with NODE_ENV=development has no middleware.
      if (!build) {
        const path = JSON.stringify("/tapes/stories.json");
        return { define: { "import.meta.env.LEXE_BOT_DEMO_MANIFEST": path } };
      }
      if (!preview) return;
      const stories = JSON.stringify(list);
      return {
        define: {
          "import.meta.env.LEXE_BOT_DEMO_STORIES": JSON.stringify(stories),
        },
      };
    },
    transformIndexHtml() {
      if (client !== "demo") return;
      return [{ tag: "meta", attrs: { name: "robots", content: "noindex" } }];
    },
    configureServer(server) {
      const read = devTapes(local);
      server.middlewares.use((req, res, next) => {
        if (!req.url?.startsWith("/tapes/")) return next();
        try {
          const file = read(req.url.slice(1));
          res.statusCode = file === undefined ? 404 : 200;
          const json = typeof file === "string";
          res.setHeader(
            "Content-Type",
            json ? "application/json" : "application/octet-stream",
          );
          res.end(file);
        } catch {
          res.statusCode = 500;
          res.end("Invalid demo stories.json");
        }
      });
    },
    generateBundle() {
      for (const files of bundles) {
        for (const [fileName, source] of files) {
          this.emitFile({ type: "asset", fileName, source });
        }
      }
    },
  };
}
