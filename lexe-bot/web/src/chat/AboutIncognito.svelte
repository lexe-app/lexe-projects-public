<script lang="ts">
import PrivacyDialog from "../privacy/PrivacyDialog.svelte";
import { NOT_SAVED } from "./incognito";

/** What an incognito chat keeps, and what others may keep of it. */
let { opener, onclose }: { opener?: HTMLElement; onclose: () => void } =
  $props();
</script>

<PrivacyDialog
  title="Incognito chat"
  cancel="Close"
  {opener}
  oncancel={onclose}
>
  <p>{NOT_SAVED}</p>
  <p>
    The model's host may briefly cache what it reads to answer faster. On a TEE
    route this cache is inside the enclave. Outside a TEE, the host reads what
    you send and may keep what its safety checks flag.
  </p>
  <p>
    Actions stay done, including files the agent writes or mail it sends. Your
    operating system can make a memory copy in swap or a crash dump.
  </p>
</PrivacyDialog>
