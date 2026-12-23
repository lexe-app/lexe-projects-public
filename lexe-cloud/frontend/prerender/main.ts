/**
 * Render the landing page into `out/` so readers can open it without
 * JavaScript. `npm run build` builds this script with `vite build --ssr`
 * and runs it after the client build.
 */

import { readFileSync, writeFileSync } from "node:fs";
import { render } from "svelte/server";
import Prerendered from "../src/lib/Prerendered.svelte";
import Landing from "../src/routes/Landing.svelte";

const OUT = "out";
const ROOT = '<div id="root"></div>';

const shell = readFileSync(`${OUT}/index.html`, "utf8");
if (!shell.includes(ROOT)) throw new Error(`index.html is missing ${ROOT}`);

// The landing page is in the entry chunk, so the shell already links all
// styles and scripts the page needs.
const { body } = render(Prerendered, { props: { page: Landing } });
const html = shell.replace(ROOT, `<div id="root">${body}</div>`);
writeFileSync(`${OUT}/landing.html`, html);
