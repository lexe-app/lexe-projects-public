<script lang="ts">
import type { VerificationView } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import {
  CHECK_YOURSELF,
  CLOUD_HOME_UNCHECKED,
  COMPUTER,
  type Fact,
  type HostLines,
  hostLines,
  INTRO,
  KEY_HOST_UNCHECKED,
  KEY_SERVICE,
  links,
  MODELS,
  modelsLines,
  SERVERS,
} from "./verification";

let {
  verification,
  now = Date.now(),
}: { verification: VerificationView; now?: number } = $props();

const cloudHome = $derived(
  hostLines(verification.cloud_home, CLOUD_HOME_UNCHECKED, now),
);
const keyHost = $derived(
  hostLines(verification.key_host, KEY_HOST_UNCHECKED, now),
);
const models = $derived(modelsLines(verification, now));
</script>

<p class="muted small">{INTRO}</p>

<h3>Your cloud home</h3>
{@render host(cloudHome)}

<h3>The key service</h3>
<p class="muted small">{KEY_SERVICE}</p>
{@render host(keyHost)}

<h3>The models</h3>
<p class="muted small">{MODELS}</p>
<p class="small">{models.reported}</p>
{#each models.services as service (service.heading)}
  <h4>{service.heading}</h4>
  {#if service.state}
    <p class={service.state.warning ? "failed" : "small"}>
      {service.state.text}
    </p>
  {/if}
  {@render facts(service.facts)}
{/each}

<h3>What Lexe's servers hold</h3>
<p class="muted small">{SERVERS}</p>

{#if verification.computer}
  <h3>A computer of yours</h3>
  <p class="muted small">{COMPUTER}</p>
{/if}

<h3>Check it yourself</h3>
<p class="muted small">{CHECK_YOURSELF}</p>
<ul class="links">
  {#each links(verification) as link (link.label)}
    <li>
      <a href={link.href} target="_blank" rel="noopener noreferrer">
        {link.label}
      </a>
    </li>
  {/each}
</ul>
{#if verification.log}
  <details>
    <summary>What this app trusts</summary>
    <dl>
      <dt>Release log</dt>
      <dd>{verification.log.name}</dd>
      <dt>Public key</dt>
      <dd class="mono">{verification.log.key}</dd>
    </dl>
  </details>
{/if}

{#snippet host(lines: HostLines)}
  {#if lines.failed}<p class="failed">{lines.failed}</p>{/if}
  {#if lines.checked}<p class="small">{lines.checked}</p>{/if}
  {@render facts(lines.facts)}
{/snippet}

{#snippet facts(list: Fact[])}
  {#if list.length}
    <ul class="facts">
      {#each list as fact (fact.text)}
        <li>
          <Icon name="check" size={16} />
          <span class="sr-only">Passed:</span>
          <div>
            <span>{fact.text}</span>
            {#if fact.link}
              <a
                class="beside"
                href={fact.link.href}
                target="_blank"
                rel="noopener noreferrer"
              >
                {fact.link.label}
              </a>
            {/if}
            {#if fact.measurements}
              <details>
                <summary>Measurements</summary>
                <dl>
                  {#each fact.measurements as m (m.name)}
                    <dt>{m.name}</dt>
                    <dd class="mono">{m.value}</dd>
                  {/each}
                </dl>
              </details>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}

<style>
  h3 {
    margin-top: var(--space-2);
  }

  h4 {
    margin: var(--space-2) 0 0;
    font-size: var(--fs-sm);
  }

  .beside {
    margin-left: var(--space-1);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: var(--fs-sm);
  }

  .facts li {
    display: flex;
    gap: var(--space-2);
    align-items: flex-start;
  }

  .facts li > :global(svg) {
    flex: none;
    margin-top: 0.15em;
    color: var(--ok-text);
  }

  .failed {
    color: var(--warn-text);
    font-size: var(--fs-sm);
  }

  summary {
    cursor: pointer;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-1) var(--space-4);
    margin: var(--space-2) 0 0;
    font-size: var(--fs-sm);
  }

  dt {
    color: var(--text-muted);
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
