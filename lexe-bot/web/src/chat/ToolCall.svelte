<script lang="ts">
import { tick } from "svelte";
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { parentPath, writtenFile } from "../files/files";
import type { Answer } from "../lib/blocks";
import { now } from "../lib/clock.svelte";
import { plural, waited, when } from "../lib/format";
import { chatPath, filesPath, followLink } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { ABOUT_TITLE } from "../settings/about";
import { memoryBlock } from "../settings/memory";
import Icon from "../ui/Icon.svelte";
import type { IconName } from "../ui/icons";
import Spinner from "../ui/Spinner.svelte";
import Branches from "./Branches.svelte";
import Disclosure from "./Disclosure.svelte";
import { expanded } from "./expanded.svelte";
import MessageFiles from "./MessageFiles.svelte";
import { tooWide, WRAP_LABEL } from "./markdown";
import ToolInput from "./ToolInput.svelte";
import {
  ABOUT_TOOL,
  failureText,
  hasInput,
  MEMORY_TOOLS,
  outputText,
  SHORT_LINES,
  SHORT_RESULTS,
  statusText,
  webResult,
  whyFailed,
} from "./tool";
import { openLiveView } from "./watch";

/**
 * A call to a tool, closed until the user opens it: what it does, how far it
 * is, whether the user denied it, why it failed and the files it gave back;
 * then, opened, its arguments, its output, a finished web call's as what it
 * found, and what it did that can't be taken back. Long output shows its
 * first lines until "Show all", and a long search its first results. Output
 * with a line too long for it has Wrap, at the end of the bar above it,
 * which wraps its long lines, or lets them scroll again.
 */
let {
  key,
  chat,
  content,
  answer,
}: {
  key: string;
  chat: string;
  content: Extract<BlockContent, { kind: "tool_call" }>;
  /** The user's answer, once given, if the call asked for one. */
  answer?: Answer;
} = $props();

/**
 * By the agent's tool names, and the fake's, in the order of the app's
 * `ToolCallCard._icons` in `blocks.dart`.
 */
const ICONS: Record<string, IconName> = {
  shell: "terminal",
  read: "file",
  write: "file",
  edit: "file",
  list: "folder",
  search: "search",
  read_file: "file",
  write_file: "file",
  remember: "bookmark",
  edit_memory: "bookmark",
  set_about_user: "user",
  web_search: "search",
  read_page: "file",
  browser_open: "file",
  browser_read: "file",
  browser_click: "pointer",
  browser_type: "pencil",
  browser_choose: "pointer",
  browser_key: "keyboard",
  browser_back: "chevron-left",
  browser_upload: "upload",
  browser_tabs: "copy",
  read_skill: "file",
  search_cloud_files: "search",
  list_cloud_folder: "folder",
  read_cloud_file: "file",
  save_cloud_file: "download",
  upload_cloud_file: "upload",
};

/** A command that exited non-zero shows its exit status, not "Failed". */
const status = $derived(statusText([content]));
const busy = $derived(
  content.status === "writing" || content.status === "running",
);
const output = $derived(outputText(content.output));
const files = $derived(
  content.output.flatMap((part) => (part.kind === "file" ? [part.file] : [])),
);
/** What a finished web call found, if this is one. */
const web = $derived(webResult(content.name, content.status, output));
/** The text shown as lines: a read page's, or else the output's. */
const text = $derived.by(() => {
  if (web) return web.kind === "page" ? web.text : "";
  return failureText(content.name, content.status, output);
});
const lines = $derived(text ? text.replace(/\n$/, "").split("\n") : []);
const found = $derived(web?.kind === "search" ? web.found : []);
/** Shows its first lines or results until "Show all". */
const cut = $derived(
  lines.length > SHORT_LINES || found.length > SHORT_RESULTS,
);
/** Why it failed, on a line, if it did. */
const failure = $derived(
  content.status === "failed"
    ? whyFailed(content.name, content.exit_code, text)
    : null,
);
const allKey = $derived(`${key}-all`);
/** The answer, as `Allowed from Laptop at 9:14 AM`. */
const answered = $derived.by(() => {
  if (!answer) return undefined;
  const by = answer.by ? ` on ${answer.by}` : "";
  const at = answer.at ? ` at ${when(answer.at)}` : "";
  return `${answer.allow ? "Allowed" : "Denied"}${by}${at}`;
});
const showAll = $derived(expanded.get(allKey) ?? false);
const wrapKey = $derived(`${key}-wrap`);
const wrapped = $derived(expanded.get(wrapKey) ?? false);
/** A line of the output, as shown, is too long for its box. */
let wide = $state(false);
/** Whether the output offers Wrap: while a line is too long, or they wrap. */
const offersWrap = $derived(lines.length > 0 && (wide || wrapped));
/**
 * Whether the input shows: a call with none, as one that lists what it has,
 * shows none.
 */
const shownInput = $derived(hasInput(content.input));
/** Whether the card has nothing to show, as such a call's before its output. */
const empty = $derived(
  !shownInput &&
    !web &&
    !lines.length &&
    !content.effects.length &&
    !answer?.at &&
    !answer?.by,
);
/** What "Show all" shows: a search's results, or else the lines. */
const hidden = $derived(
  found.length ? plural(found.length, "result") : plural(lines.length, "line"),
);
/** Where Files shows the file a finished write or edit wrote. */
const written = $derived.by(() => {
  const path = writtenFile(content.name, content.status, content.input);
  const home = views.chat?.home;
  return path && home ? filesPath(home, parentPath(path), path) : null;
});
/**
 * The chat's home, whose browser a working call uses, if it may be watched.
 * The header's "Browser" opens the same view, so a finished call has none.
 */
const watchHome = $derived(
  content.watch && busy ? views.chat?.home : undefined,
);
/** The home whose memory a finished memory call changed, or tried to. */
const memoryHome = $derived(
  MEMORY_TOOLS.has(content.name ?? "") &&
    (content.status === "done" || content.status === "failed")
    ? (views.chat?.home ?? null)
    : null,
);

/** Whether a finished call changed what the user set about themselves. */
const aboutChanged = $derived(
  content.name === ABOUT_TOOL &&
    (content.status === "done" || content.status === "failed"),
);

/** Watches whether `code`, the output's, has a line too long for its box. */
function watchWidth(code: Element) {
  const observer = new ResizeObserver(() => (wide = tooWide(code)));
  observer.observe(code);
  return () => observer.disconnect();
}

/** Follows the link to Settings, and focuses `home`'s memory there. */
async function showMemory(e: MouseEvent, home: string) {
  if (!followLink(e, "/settings")) return;
  await tick();
  document.getElementById(memoryBlock(home))?.focus();
}

/** Follows the link to Settings, and focuses its About you there. */
async function showAbout(e: MouseEvent) {
  if (!followLink(e, "/settings")) return;
  await tick();
  document.getElementById(ABOUT_TITLE)?.focus();
}
</script>

<div class="tool">
  <Disclosure {key}>
    {#snippet summary()}
      {@const since = content.working_since}
      {@const clock = since === null ? null : waited(since, now())}
      <span class="icon">
        <Icon name={ICONS[content.name ?? ""] ?? "zap"} size={15} />
      </span>
      <span class={["action", content.status === "waiting" && "waits"]}>
        {content.title.action}
      </span>
      {#if content.title.detail}
        <span class="detail">{content.title.detail}</span>
      {/if}
      {#if content.status === "done"}
        <span class="sr-only">{status}</span>
      {:else}
        <!-- Only a call that waits for the user has a color: a failure is
        routine, as the agent tries another way. A denied call's status says
        how it was answered. -->
        <span
          class={["pill", content.status === "waiting" && "warn"]}
          title={answer && !answer.allow ? answered : undefined}
        >
          {#if busy}
            <Spinner size={10} /><span class="sr-only">{status}</span>
            {clock}
          {:else}
            {status}
          {/if}
        </span>
      {/if}
      {#if failure}<span class="why">{failure}</span>{/if}
      <!-- A failed call may still have done something, such as a mail that
      may have gone, which its title doesn't say. -->
      {#if content.status === "failed"}
        {#each content.effects as effect, i (i)}
          <span class="why">{effect.what}</span>
        {/each}
      {/if}
    {/snippet}
    {#if !empty}
      <div class="card">
        <!-- The bar above the output shows only with something to hold. -->
        {#if shownInput || offersWrap}
          <div class={["bar", !shownInput && "slim"]}>
            {#if shownInput}
              <div class="input"><ToolInput input={content.input} /></div>
            {/if}
            {#if offersWrap}
              <button
                type="button"
                class="ghost icon sm wrap"
                aria-label={WRAP_LABEL}
                title={WRAP_LABEL}
                aria-pressed={wrapped}
                onclick={() => expanded.set(wrapKey, !wrapped)}
              >
                <Icon name="wrap-text" />
              </button>
            {/if}
          </div>
        {/if}
        <!-- What came from outside is text, and links as a reply's links do. -->
        {#if web?.kind === "search"}
          <ul class="found">
            {#each cut && !showAll ? found.slice(0, SHORT_RESULTS) : found as page}
              <li>
                <span class="title">{@render link(page.title, page.href)}</span>
                <span class="site">{page.site}</span>
                {#if page.text}<span class="text">{page.text}</span>{/if}
              </li>
            {:else}
              <li class="site">No results</li>
            {/each}
          </ul>
        {:else if web?.kind === "page"}
          <div class="page">
            {#if web.title}<p class="title">{web.title}</p>{/if}
            <p>{@render link(web.url, web.href)}</p>
            {#if web.lines}<p class="note">Lines {web.lines}</p>{/if}
          </div>
        {/if}
        {#if lines.length}
          <!-- Focusable, so that the keyboard can scroll long lines. -->
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <!-- biome-ignore lint/a11y/noNoninteractiveTabindex: as above. -->
          <pre class={["output sideways", (web || wrapped) && "wrap"]} tabindex="0"><code
              {@attach watchWidth}
              >{cut && !showAll
                ? lines.slice(0, SHORT_LINES).join("\n")
                : lines.join("\n")}</code
            ></pre>
        {/if}
        {#if cut}
          <div class="more">
            <button
              type="button"
              class="ghost sm"
              onclick={() => expanded.set(allKey, !showAll)}
            >
              {showAll ? "Show less" : `Show all ${hidden}`}
            </button>
          </div>
        {/if}
        {#each content.effects as effect, i (i)}
          <div class="effect">
            <p>
              <Icon name="zap" size={14} />
              <span class="what">{effect.what}</span>
              <span class="note">Going back won't undo this action</span>
            </p>
            <ToolInput input={effect.detail} />
          </div>
        {/each}
        <!-- With neither who nor when, the row's status says it all. -->
        {#if answer?.at || answer?.by}
          <p class="answered">
            <Icon name={answer.allow ? "shield-check" : "shield-x"} size={14} />
            {answered}
          </p>
        {/if}
      </div>
    {/if}
  </Disclosure>
  {#if files.length}
    <div class="files"><MessageFiles {files} align="start" /></div>
  {/if}
  {#if written}
    <!-- Files offers the way back to this call. -->
    <a
      class="open"
      href={written}
      onclick={(e) => followLink(e, written, chatPath(chat, key))}
    >
      <Icon name="folder" size={14} /> Open in Files
    </a>
  {/if}
  {#if watchHome}
    {@const home = watchHome}
    <button
      type="button"
      class="open"
      onclick={() => openLiveView(chat, home, false)}
    >
      <Icon name="eye" size={14} /> Watch
    </button>
  {/if}
  {#if memoryHome}
    {@const home = memoryHome}
    <a class="open" href="/settings" onclick={(e) => showMemory(e, home)}>
      <Icon name="bookmark" size={14} /> What your agent remembers
    </a>
  {/if}
  {#if aboutChanged}
    <a class="open" href="/settings" onclick={showAbout}>
      <Icon name="user" size={14} /> About you
    </a>
  {/if}
  {#if content.branches}<Branches {chat} branches={content.branches} />{/if}
</div>

{#snippet link(text: string, href: string | null)}
  {#if href}
    <a {href} target="_blank" rel="noopener noreferrer nofollow">{text}</a>
  {:else}
    {text}
  {/if}
{/snippet}

<style>
  .tool {
    min-width: 0;
  }

  .icon {
    display: inline-flex;
    flex: none;
  }

  .open {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    margin-top: var(--space-1);
    color: var(--accent);
    font-size: var(--fs-xs);
    font-weight: var(--fw-strong);
    text-decoration: none;
  }

  .open:hover {
    text-decoration: underline;
  }

  button.open {
    height: auto;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: none;
  }

  /* Quieter than a reply's words, so that a run of calls doesn't outweigh
   * the reply. A call that waits is the row to see, so its action stays
   * strong, as does a hovered one. */
  .action {
    flex: none;
    color: var(--text-2);
  }

  .action.waits,
  :global(.toggle:hover) .action {
    color: var(--text-strong);
  }

  .detail,
  .why {
    min-width: 0;
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 400;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pill {
    flex: none;
  }

  .files {
    margin-top: var(--space-2);
  }

  .card {
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  /* Each part is ruled off from the one above it. */
  .card > :first-child {
    border-top: 0;
  }

  pre {
    margin: 0;
    padding: var(--space-3) var(--space-4);
    font-size: 0.8125rem;
    line-height: 1.55;
  }

  pre code {
    font-size: inherit;
  }

  /* The input, and at its end Wrap, level with its first line. */
  .bar {
    display: flex;
    align-items: flex-start;
  }

  .input {
    flex: 1;
    min-width: 0;
    color: var(--text-2);
  }

  .input :global(pre) {
    padding: var(--space-3) var(--space-4);
  }

  /* Quiet until hovered or on. */
  .bar .wrap {
    flex: none;
    width: 1.75rem;
    height: 1.75rem;
    margin: var(--space-2) var(--space-1) 0 auto;
    color: var(--text-muted);
  }

  .bar .wrap:hover,
  .bar .wrap[aria-pressed="true"] {
    color: var(--text-strong);
  }

  .bar .wrap[aria-pressed="true"] {
    background: var(--surface-3);
  }

  /* With no input, a bar as slim as a code block's. */
  .bar.slim .wrap {
    margin-block: var(--space-1);
  }

  /* Lines too long for the box scroll sideways: see `.sideways`. */
  .output {
    --sideways-bg: var(--surface-2);
    max-height: 32rem;
    padding-inline: 0;
    border-top: 1px solid var(--border);
    color: var(--text-strong);
  }

  /* As wide as its longest line, or the box if wider, for `tooWide` in
   * `./markdown` to see that change, and to span all that scrolls. */
  .output code {
    display: block;
    width: max-content;
    min-width: 100%;
    padding: 0 var(--space-4);
  }

  /* A read page's text is prose, so its lines wrap, as do those the user
   * wraps. */
  .output.wrap {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .output.wrap code {
    width: auto;
  }

  .more {
    display: flex;
    gap: var(--space-1);
    margin: var(--space-1) var(--space-2) var(--space-2);
  }

  .found,
  .page {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: 0;
    padding: var(--space-3) var(--space-4);
    border-top: 1px solid var(--border);
    font-size: var(--fs-sm);
    list-style: none;
    overflow-wrap: anywhere;
  }

  .page {
    gap: var(--space-1);
  }

  .found li {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .page p {
    margin: 0;
  }

  .title {
    color: var(--text-strong);
    font-weight: var(--fw-strong);
  }

  .card a {
    color: var(--accent);
    text-decoration: underline;
    text-decoration-thickness: 1px;
  }

  .site,
  .note {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .text {
    display: -webkit-box;
    overflow: hidden;
    color: var(--text-2);
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .effect {
    border-top: 1px solid var(--border);
    color: var(--text-2);
  }

  .effect p {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-2);
    align-items: center;
    margin: 0;
    padding: var(--space-2) var(--space-4) 0;
    font-size: var(--fs-sm);
  }

  .effect .what {
    color: var(--text-strong);
  }

  .effect :global(pre) {
    padding: var(--space-2) var(--space-4) var(--space-3);
  }

  .answered {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    padding: var(--space-2) var(--space-4);
    border-top: 1px solid var(--border);
    font-size: var(--fs-sm);
  }

  .answered {
    color: var(--text-2);
  }
</style>
