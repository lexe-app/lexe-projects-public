/**
 * Prerenders the landing page into the client build in `out/`, so it reads
 * without JavaScript. `npm run build` builds this with `vite build --ssr`
 * and runs it after the client build.
 */

import { readFileSync, writeFileSync } from "node:fs";
import { render } from "svelte/server";
import Prerendered from "../src/lib/Prerendered.svelte";
import Landing from "../src/routes/Landing.svelte";

const OUT = "out";
const ROOT = '<div id="root"></div>';

const shell = readFileSync(`${OUT}/index.html`, "utf8");
if (!shell.includes(ROOT)) throw new Error(`index.html has no ${ROOT}`);

// The landing page is in the entry chunk, whose styles and script the shell
// already links.
const { body } = render(Prerendered, { props: { page: Landing } });
const html = shell.replace(ROOT, `<div id="root">${body}</div>`);
writeFileSync(`${OUT}/landing.html`, html);
