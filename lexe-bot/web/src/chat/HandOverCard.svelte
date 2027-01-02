<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import QuestionCard from "./QuestionCard.svelte";
import { openLiveView } from "./watch";

/**
 * The agent hands the user its browser for a task: a question's card of the
 * task and its answers, with "Open the browser", which opens the live view
 * in control, until it is answered.
 */
let {
  chat,
  content,
  running,
  sends = true,
  onanswer,
}: {
  chat: string;
  content: Extract<BlockContent, { kind: "hand_over" }>;
  /** A turn runs in the chat, so an answer would wait behind it. */
  running: boolean;
  /** A message may be sent, which an answer is. */
  sends?: boolean;
  /** As `QuestionCard` takes it. */
  onanswer?: (text: string) => void;
} = $props();

const home = $derived(views.chat?.home);
</script>

<QuestionCard
  {chat}
  question={content.task}
  options={content.answers}
  status={content.state}
  {running}
  {sends}
  {onanswer}
>
  {#if content.state.kind !== "answered" && home}
    {@const at = home}
    <button type="button" onclick={() => openLiveView(chat, at, true)}>
      <Icon name="pointer" size={14} /> Open the browser
    </button>
  {/if}
</QuestionCard>
