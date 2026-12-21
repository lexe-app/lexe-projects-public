<script lang="ts">
import type { ChatView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";

/** Stops `chat`'s turn; muted while the turn waits on the person. */
let { chat }: { chat: ChatView } = $props();
</script>

<button
  type="button"
  class={["icon stop", chat.run === "waiting_approval" && "secondary"]}
  aria-label="Stop"
  title="Stop"
  onclick={() => dispatch({ kind: "stop", chat: chat.id })}
>
  <Icon name="stop" size={14} />
</button>

<style>
  .stop {
    flex: none;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: 50%;
  }
</style>
