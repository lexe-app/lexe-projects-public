<script lang="ts">
import { onMount } from "svelte";
import * as api from "../../lib/api";
import { LOG_POLICY } from "../../lib/desktop/policy";
import { date, short } from "../../lib/format";
import Link from "../../lib/Link.svelte";
import {
  getKmsLog,
  getTransparencyLog,
  type ImageRelease,
  type KmsLogSummary,
  type TransparencyLog,
} from "../../lib/transparency/api";
import { kmsHosts } from "../../lib/transparency/kms";
import { arrange, builderBound } from "../../lib/transparency/log";
import { SOURCE_URL } from "../../lib/transparency/source";

/**
 * `/transparency`: the release log that every host's image must be in, and
 * the KMS log of the hosts that keep desktops' cached keys, as the backend
 * read and verified them. For everyone, signed in or not.
 */

/**
 * Whether the site's built-in log policy needs witnesses to cosign a
 * checkpoint, which the lead claims only if so. Read from the policy, not the
 * fetched log, so that the lead stays put as the page loads.
 */
const witnessed = (LOG_POLICY.witness_threshold ?? 0) > 0;

let log = $state<TransparencyLog | null>();
let error = $state("");
let kmsLog = $state<KmsLogSummary | null>();
let kmsError = $state("");

/** What `get` fetches, or `null` if it isn't published: a 404. */
async function published<T>(get: () => Promise<T>): Promise<T | null> {
  try {
    return await get();
  } catch (e) {
    if (e instanceof api.ApiError && e.status === 404) return null;
    throw e;
  }
}

onMount(() => {
  published(getTransparencyLog).then(
    (fetched) => (log = fetched),
    (e) => (error = api.errorMessage(e)),
  );
  published(getKmsLog).then(
    (fetched) => (kmsLog = fetched),
    (e) => (kmsError = api.errorMessage(e)),
  );
});

const arranged = $derived(log && arrange(log.entries));
const hosts = $derived(kmsLog && kmsHosts(kmsLog));
const cosigned = $derived(
  log?.witnesses.filter((w) => w.cosigned_at !== null).length ?? 0,
);

/** The measurements `image` predicts on each platform it supports. */
function measurements(image: ImageRelease): [string, string][] {
  const { azure_cvm: azure, tdx } = image;
  const rows: [string, string][] = [];
  if (azure) {
    rows.push(["Azure PCR 4", azure.pcr4]);
    rows.push(["Azure PCR 9", azure.pcr9]);
    rows.push(["Azure PCR 11", azure.pcr11]);
  }
  if (tdx) {
    rows.push(["TDX MRTD", tdx.mrtd]);
    const rtmrs = [tdx.rtmr0, tdx.rtmr1, tdx.rtmr2, tdx.rtmr3];
    for (const [i, rtmr] of rtmrs.entries()) {
      rows.push([`TDX RTMR ${i}`, rtmr]);
    }
  }
  return rows;
}
</script>

<h1>Transparency</h1>
<p class="lead narrow">
  {#if witnessed}
    Every lexe.cloud host boots an image from this log. Your browser trusts a
    host only if it measures as a release here: signed by Lexe, in a checkpoint
    that independent witnesses cosigned, and not revoked. So Lexe can't show
    you a release the rest of the world can't see{#if SOURCE_URL}, and anyone
      can rebuild a release and check it{/if}.
  {:else}
    Every lexe.cloud host boots an image from this log. Your browser trusts a
    host only if it measures as a release here: signed by Lexe, in the log's
    signed checkpoint, and not revoked. No independent witnesses cosign this
    log yet, so that everyone is shown the same log rests on Lexe's
    word{#if SOURCE_URL}; anyone can still rebuild a release and check
      it{/if}.
  {/if}
</p>
<p class="narrow">
  To check a running host against this log, or to rebuild a release
  yourself, see <Link href="/verify">Verify</Link>.
</p>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if log === undefined}
  <p class="muted" role="status">Loading…</p>
{:else if log === null || !arranged}
  <p class="notice">The release log isn't published yet.</p>
{:else}
  <h2>Checkpoint</h2>
  <div class="card">
    <dl>
      <dt>Log</dt>
      <dd class="mono">
        <a href="https://{log.origin}/checkpoint">{log.origin}</a>
      </dd>
      <dt>Entries</dt>
      <dd>{log.tree_size}</dd>
      <dt>Root hash</dt>
      <dd class="mono">{log.root_hash}</dd>
      <dt>Log key</dt>
      <dd class="mono">{log.log_key}</dd>
      <dt>Release key</dt>
      <dd class="mono">{log.release_key}</dd>
      <dt>Read</dt>
      <dd>{date(log.read_at)}</dd>
    </dl>
    <pre class="code">{log.checkpoint}</pre>
  </div>

  <h2>Witnesses</h2>
  <p>
    {cosigned} of {log.witnesses.length} witnesses cosigned this checkpoint;
    clients need {log.witness_threshold}.
  </p>
  {#if cosigned < log.witness_threshold}
    <p class="notice">
      Too few witnesses have cosigned so far. Clients won't trust the releases
      this checkpoint adds until enough do.
    </p>
  {/if}
  <div class="table-scroll">
    <table>
      <thead>
        <tr>
          <th scope="col">Witness</th>
          <th scope="col">Key</th>
          <th scope="col">Cosigned</th>
        </tr>
      </thead>
      <tbody>
        {#each log.witnesses as witness (witness.key)}
          <tr>
            <td class="mono">{witness.name}</td>
            <td class="mono small">{witness.key}</td>
            <td>
              {#if witness.cosigned_at === null}
                <span class="muted">Not yet</span>
              {:else}
                {date(witness.cosigned_at)}
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>

  <h2>Releases</h2>
  {#each arranged.releases as release (release.index)}
    <article class="card release">
      <h3>
        {release.version}
        {#if release.image.debug}<span class="pill">debug</span>{/if}
        {#if release.revoked !== null}<span class="pill error">revoked</span
          >{/if}
      </h3>
      <dl>
        <dt>Published</dt>
        <dd>{date(release.published_at)}, entry {release.index}</dd>
        <dt>Image</dt>
        <dd class="mono">{release.image.image_id}</dd>
        <dt>Source commit</dt>
        <dd>
          <span class="mono">{release.image.revision}</span>
          {#if release.image.revision === "dirty"}
            <span class="muted"
              >(not built from a commit, so nobody else can rebuild it)</span
            >
          {:else if builderBound(release.version)}
            <span class="muted"
              >(no other machine has rebuilt this image)</span
            >
          {/if}
        </dd>
        {#each measurements(release.image) as [name, value] (name)}
          <dt>{name}</dt>
          <dd class="mono">{value}</dd>
        {/each}
        {#if release.revoked !== null}
          <dt>Revoked</dt>
          <dd class="error">{release.revoked}</dd>
        {/if}
      </dl>
    </article>
  {:else}
    <p class="muted">No releases yet.</p>
  {/each}

  <h2>Revocations</h2>
  {#if arranged.revocations.length === 0}
    <p class="muted">None.</p>
  {:else}
    <div class="table-scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">Image</th>
            <th scope="col">Release</th>
            <th scope="col">Why</th>
            <th scope="col">Published</th>
          </tr>
        </thead>
        <tbody>
          {#each arranged.revocations as revocation (revocation.index)}
            <tr>
              <td class="mono small">{revocation.image_id}</td>
              <td>{revocation.version ?? "Not in the log"}</td>
              <td>{revocation.reason}</td>
              <td>{date(revocation.published_at)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
{/if}

<h2>KMS hosts</h2>
<p class="narrow">
  A KMS host (key management service) keeps the keys that let a desktop wake
  while its owner is away, and runs no desktops itself. When a release
  replaces it, it hands those keys to the next KMS host and signs the handoff.
  The KMS log records each KMS host, with the report its hardware signed, and
  each handoff, as the old host signed it.
</p>
<p class="narrow">
  The Lexe server that runs this site and starts the hosts writes this log,
  with a key of its own. That key can't invent a KMS host or a handoff: each
  report is signed by the host's hardware, and each handoff by the host that
  gave the keys up. It could leave one out. And no independent witnesses
  cosign this log yet, so that everyone is shown the same log rests on Lexe's
  word. To check the whole log yourself, run
  <code>lexe-cloud-log audit</code>.
</p>

{#if kmsError}
  <p class="error" role="alert">{kmsError}</p>
{:else if kmsLog === undefined}
  <p class="muted" role="status">Loading…</p>
{:else if kmsLog === null || !hosts}
  <p class="notice">No KMS log is published here.</p>
{:else}
  <div class="table-scroll">
    <table>
      <thead>
        <tr>
          <th scope="col">KMS host</th>
          <th scope="col">Release</th>
          <th scope="col">Since</th>
          <th scope="col">Took over from</th>
        </tr>
      </thead>
      <tbody>
        {#each hosts as host (host.index)}
          <tr>
            <td>
              <a
                class="mono"
                href={host.report_url}
                title="Its report. Certificate key {host.cert_key}, VM {host.vm}"
                >{short(host.cert_key)}</a
              >
            </td>
            <td>{host.release}</td>
            <td>{date(host.since)}</td>
            <td>
              {#if host.took_over_from === null}
                <span class="muted">No handoff in this log</span>
              {:else}
                <span class="mono" title={host.took_over_from}
                  >{short(host.took_over_from)}</span
                >
              {/if}
            </td>
          </tr>
        {:else}
          <tr><td colspan="4" class="muted">No KMS hosts yet.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>

  <h3>The KMS log's checkpoint</h3>
  <div class="card">
    <dl>
      <dt>Log</dt>
      <dd class="mono">
        <a href="https://{kmsLog.origin}/checkpoint">{kmsLog.origin}</a>
      </dd>
      <dt>Entries</dt>
      <dd>{kmsLog.tree_size}</dd>
      <dt>Root hash</dt>
      <dd class="mono">{kmsLog.root_hash}</dd>
      <dt>Log key</dt>
      <dd class="mono">{kmsLog.log_key}</dd>
      <dt>Read</dt>
      <dd>{date(kmsLog.read_at)}</dd>
    </dl>
    <pre class="code">{kmsLog.checkpoint}</pre>
  </div>
{/if}
