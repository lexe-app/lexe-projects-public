<script lang="ts">
import type { Snippet } from "svelte";
import type { QuestionState } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";

/**
 * The agent asks the user to choose: the question, `children` if any, and,
 * under "Reply with:", a button per option, which sends the option's text as
 * the user's message. Once a message follows, its option, if it is one, stays
 * marked. `onanswer`, if given, sends it instead, and may ask first.
 */
let {
  chat,
  question,
  options,
  status,
  running,
  sends = true,
  onanswer,
  children,
}: {
  chat: string;
  question: string;
  options: string[];
  status: QuestionState;
  /** A turn runs in the chat, so an answer would wait behind it. */
  running: boolean;
  /** A message may be sent, which an answer is. */
  sends?: boolean;
  onanswer?: (text: string) => void;
  children?: Snippet;
} = $props();

/** Set by a tap, so that the buttons die before the send shows. */
let sent = $state(false);

const answered = $derived(status.kind === "answered");
const picked = $derived(
  status.kind === "answered" ? status.picked : null,
);
const live = $derived(!answered && !running && !sent && sends);

function pick(option: string) {
  if (!live) return;
  if (onanswer) return onanswer(option);
  sent = true;
  dispatch({ kind: "send", chat, text: option, model: null });
}
</script>

<section class={["question", answered && "answered"]}>
  <fieldset>
    <legend>{question}</legend>
    {@render children?.()}
    {#if !answered}<p class="muted small">Reply with:</p>{/if}
    {#each options as option, index (index)}
      <button
        type="button"
        class={["secondary", index === picked && "picked"]}
        disabled={!live}
        aria-pressed={answered ? index === picked : undefined}
        onclick={() => pick(option)}
      >
        {#if index === picked}<Icon name="check" size={14} />{/if}
        {option}
      </button>
    {/each}
  </fieldset>
</section>

<style>
  .question {
    padding: var(--space-4);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
  }

  .question.answered {
    border-color: var(--border);
    box-shadow: none;
  }

  fieldset {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-2);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: var(--space-3);
    padding: 0;
    color: var(--text-strong);
    overflow-wrap: anywhere;
  }

  /* An option of up to 80 characters wraps rather than overflows. */
  button {
    max-width: 100%;
    height: auto;
    min-height: 2.5rem;
    padding-block: var(--space-2);
    line-height: 1.3;
    justify-content: flex-start;
    text-align: start;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  button.picked:disabled {
    opacity: 1;
  }

  @media (max-width: 639px) {
    fieldset {
      align-items: stretch;
    }
  }
</style>
