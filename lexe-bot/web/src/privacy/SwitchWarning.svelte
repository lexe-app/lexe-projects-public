<script lang="ts">
import type { Snippet } from "svelte";
import type {
  PrivacyLevelView,
  PrivacyRestrictionsView,
} from "../../wasm/lexe_bot_wasm.js";
import PrivacyDialog from "./PrivacyDialog.svelte";

/**
 * Asks the person to confirm that a chat's next message goes to a model at
 * `level`, which takes the chat's history there.
 */
let {
  title,
  level,
  restrictions,
  action,
  opener,
  onconfirm,
  oncancel,
  children,
}: {
  title: string;
  level: PrivacyLevelView | null;
  restrictions?: PrivacyRestrictionsView;
  /** What its button that goes ahead says. */
  action: string;
  opener?: HTMLElement;
  onconfirm: () => void;
  oncancel: () => void;
  /** More under the warning. */
  children?: Snippet;
} = $props();

const nextMessage = {
  tee: "Your next message goes only to a model in checked secure hardware.",
  zdr: "The model’s host can read your next message outside a TEE.",
  unchecked:
    "Whoever runs the model can read your next message. This home connects directly without checking the route.",
  unknown: "We can’t tell who can read your next message on this route.",
};
</script>

<PrivacyDialog {title} cancel="Cancel" {opener} {oncancel}>
  <p>{nextMessage[level ?? "unknown"]}</p>
  <p>
    Your next message can include this chat’s history, attachments, summaries
    and tool results, including memories quoted in them.
    {#if restrictions?.non_tee_memory_allowed}
      It can also include new shared memory.
    {/if}
  </p>
  <p>Switching back can’t undo what you send.</p>
  {@render children?.()}
  {#snippet actions()}
    <button type="button" onclick={onconfirm}>{action}</button>
  {/snippet}
</PrivacyDialog>
