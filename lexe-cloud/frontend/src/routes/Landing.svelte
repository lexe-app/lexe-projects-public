<script lang="ts">
import {
  DATA_SENT_NOTE,
  DEFAULT_PRICES,
  price,
} from "../lib/credits/money";
import Link from "../lib/Link.svelte";
import { signedIn } from "../lib/session.svelte";
import { SOURCE_URL } from "../lib/transparency/source";
import VerifyPill from "./verify/VerifyPill.svelte";

/** What a host boots: public only once its source is. */
const IMAGE = SOURCE_URL
  ? "Every host boots one public, reproducible image."
  : "Every host boots one image, named in a public log.";

const SECTIONS: { title: string; body: string; link?: [string, string] }[] = [
  {
    title: "Step in when your agent gets stuck",
    body: "Open the same desktop in your own browser to sign in to a website or solve a captcha, and your agent carries on from there. Your agent never needs your passwords.",
  },
  {
    title: "Only you can see in",
    body: "The computer runs inside an Intel TDX confidential VM, and its disk is encrypted with a key derived from a secret only you hold. Lexe can't see its screen, its files or its sign-ins.",
  },
  {
    title: "Check it yourself",
    body: `${IMAGE} Your browser verifies what a host runs before it hands over your secret.`,
    link: ["/verify", "Verify a host now"],
  },
  {
    title: "Pay by the hour awake",
    body: "The computer sleeps when idle and wakes at your agent's next step. Prepaid credits cover the hours awake, the gigabytes stored and the gigabytes sent. No KYC: your account is a key, not an identity.",
  },
];

/** The tiers, and their prices once offered. */
const PLANS = [
  {
    name: "Shared",
    isolation: "Own container, shared host",
    prices: DEFAULT_PRICES,
  },
  { name: "Dedicated", isolation: "Own confidential VM", prices: undefined },
];
</script>

<section class="hero">
  <VerifyPill />
  <h1>A private computer for your AI agent.</h1>
  <p class="lead">
    lexe.cloud is an agent computer: a desktop in the cloud with a browser your
    agent drives. It runs in hardware that keeps everyone else out, including
    us.
  </p>
  {#if signedIn()}
    <Link href="/app" class="button large">Go to your desktop</Link>
  {:else}
    <Link href="/app" class="button large">Try it for $1</Link>
    <p class="trial muted">
      About 2 hours of desktop. Add more when you want it.
    </p>
  {/if}
</section>

<section class="card browser" aria-labelledby="browser">
  <div>
    <h2 id="browser">A browser your agent can drive</h2>
    <p class="lead">
      Your agent works websites built for people: it opens a page, reads it,
      clicks, fills in forms, and uploads and downloads files. The browser keeps
      its sign-ins between tasks.
    </p>
  </div>
  <figure>
    <pre class="code"><span class="prompt">$ </span>lexe-cloud browser open portal.example.com/invoices
<span class="prompt">$ </span>lexe-cloud browser snapshot -i
<span class="prompt">$ </span>lexe-cloud browser fill e5 'December' --enter
<span class="prompt">$ </span>lexe-cloud browser click e12
<span class="prompt">$ </span>lexe-cloud browser download invoice-2026-12.pdf</pre>
    <figcaption class="muted small">
      Your agent drives the browser with the <span class="nowrap">lexe-cloud</span>
      CLI, one command a step.
    </figcaption>
  </figure>
</section>

<section class="features" aria-label="Why lexe.cloud">
  {#each SECTIONS as section (section.title)}
    <article class="card">
      <h2>{section.title}</h2>
      <p>{section.body}</p>
      {#if section.link}
        {@const [href, text] = section.link}
        <p><Link {href}>{text}</Link></p>
      {/if}
    </article>
  {/each}
</section>

<section class="pricing" aria-labelledby="pricing">
  <h2 id="pricing">Pricing</h2>
  <div class="table-scroll">
    <table>
      <thead>
        <tr>
          <th scope="col">Tier</th>
          <th scope="col">Isolation</th>
          <th scope="col">Per hour awake</th>
          <th scope="col">Per GB-month stored</th>
          <th scope="col">Per GB sent</th>
        </tr>
      </thead>
      <tbody>
        {#each PLANS as plan (plan.name)}
          <tr>
            <th scope="row">{plan.name}</th>
            <td>{plan.isolation}</td>
            {#if plan.prices}
              <td>{price(plan.prices.awake_hour_cents)}</td>
              <td>{price(plan.prices.disk_gb_month_cents)}</td>
              <td>{price(plan.prices.data_gb_cents)}</td>
            {:else}
              <td colspan="3">Not offered yet</td>
            {/if}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  <p class="muted small">{DATA_SENT_NOTE}</p>
</section>

<style>
  .trial {
    margin: 0.75rem 0 0;
  }

  .nowrap {
    white-space: nowrap;
  }
</style>
