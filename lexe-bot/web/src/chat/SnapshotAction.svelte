<script lang="ts">
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";

let { chat, node }: { chat: string; node: string } = $props();
</script>

<button
  type="button"
  role="menuitem"
  onclick={() => dispatch({ kind: "review_snapshot", chat, through: node })}
>
  <Icon name="link" size={16} />
  Share snapshot
</button>
