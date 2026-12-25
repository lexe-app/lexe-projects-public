<script lang="ts">
import { onMount } from "svelte";
import { time } from "../../lib/format";
import Link from "../../lib/Link.svelte";
import { site } from "../../lib/site.svelte";
import { getTransparencyLog } from "../../lib/transparency/api";
import {
  arrange,
  builderBound,
  FIRST_REPRODUCIBLE,
} from "../../lib/transparency/log";
import { SOURCE_URL } from "../../lib/transparency/source";
import type { HostKind } from "../../lib/verify/api";
import {
  checkHost,
  type Outcome,
  type Overall,
  overall,
  verdict,
} from "../../lib/verify/checks";
import {
  evidence,
  fileHref,
  policyFile,
  setupCommands,
  verifyCommand,
} from "../../lib/verify/evidence";
import HostCard from "./HostCard.svelte";

/**
 * `/verify`: the visitor's browser checks the report of a host running now,
 * of each kind, as it checks a desktop's host before opening it, and the
 * steps to check one without this page. For everyone, signed in or not.
 */

const HOSTS: { kind: HostKind; title: string; about: string }[] = [
  {
    kind: "desktops",
    title: "A desktop host",
    about: "A running host selected by the relay. It may already be in use.",
  },
  {
    kind: "keys",
    title: "The key service's host",
    about: "It keeps the keys of desktops that wake unattended.",
  },
];

const CHECKING: Record<HostKind, Outcome> = {
  desktops: { state: "checking" },
  keys: { state: "checking" },
};

// Raw: each outcome is replaced whole as its host's check finishes.
let outcomes = $state.raw(CHECKING);
let checkedAt = $state<number | null>(null);
/** Each check's own number, so that an earlier one's late answer is dropped. */
let checks = 0;

/** Checks each host for a fresh nonce; each card fills in as its check ends. */
async function check() {
  const current = ++checks;
  outcomes = CHECKING;
  checkedAt = null;
  await Promise.all(
    HOSTS.map(async ({ kind }) => {
      const outcome = await checkHost(kind);
      if (current === checks) outcomes = { ...outcomes, [kind]: outcome };
    }),
  );
  if (current === checks) checkedAt = Date.now() / 1000;
}

onMount(check);

/** Whether the log holds a release before `FIRST_REPRODUCIBLE`. */
let anyBuilderBound = $state(false);

onMount(async () => {
  try {
    const { entries } = await getTransparencyLog();
    const { releases } = arrange(entries);
    anyBuilderBound = releases.some((r) => builderBound(r.version));
  } catch {
    // Without the log, there are no such releases to explain.
  }
});

/** The published source checked out at a release's commit, if published. */
const checkout = SOURCE_URL
  ? `git clone ${SOURCE_URL} source && cd source\ngit checkout <commit>\n`
  : "";

/** What the status line says, for everyone and for screen readers. */
const STATUS: Record<Overall, string> = {
  checking: "Checking the hosts…",
  trusted: "Both hosts passed the required checks. See which checks ran below.",
  untrusted: "A host failed a check, so this page does not trust it.",
  fake: "This server's hosts give fake evidence, so nothing was checked.",
  unchecked: "No host could be checked.",
  partial: "Not every host could be checked.",
};

const shown = $derived(overall(HOSTS.map(({ kind }) => outcomes[kind])));
const checking = $derived(shown === "checking");
const checkedAtText = $derived(
  !checking && checkedAt ? `Checked at ${time(checkedAt)}.` : null,
);

/** What each host that answered with real evidence gave, to download. */
const evidences = $derived(
  HOSTS.flatMap(({ kind, title }) => {
    const outcome = outcomes[kind];
    if (outcome.state !== "checked") return [];
    const found = evidence(kind, outcome.nonce, outcome.relayed);
    return found ? [{ title, evidence: found }] : [];
  }),
);
const fake = $derived(
  HOSTS.some(({ kind }) => verdict(outcomes[kind]) === "fake"),
);
const policy = $derived(policyFile(site.deployEnv));
</script>

<h1>Verify</h1>
<p class="lead narrow">
  Don't take our word for it. This page asks a lexe.cloud host that is
  running right now to prove what it is, and your browser checks the proof.
</p>

<section aria-labelledby="check-now">
  <h2 id="check-now">Check a host now</h2>
  <p class="narrow">
    Your browser makes up a random number, asks for a report on it from each
    kind of host, and checks each report with the same code that checks your
    own desktop's host before you open it.
  </p>
  <div class="status-row">
    <p role="status">
      {STATUS[shown]}
      {#if checkedAtText}<span class="nowrap">{checkedAtText}</span>{/if}
    </p>
    <button type="button" class="secondary" onclick={check} disabled={checking}
      >Check again</button
    >
  </div>
  <div class="cards">
    {#each HOSTS as { kind, title, about } (kind)}
      <HostCard {kind} {title} {about} outcome={outcomes[kind]} />
    {/each}
  </div>
</section>

<section aria-labelledby="shows">
  <h2 id="shows">What this does and does not show</h2>
  <div class="narrow">
    <p>
      A pass shows that a machine with genuine Intel TDX hardware, in
      Microsoft Azure, booted exactly the image of a release in the public log,
      and answered this page just now. TDX encrypts such a machine's memory, to
      keep it from the cloud it runs in.
    </p>
    <p>
      What keeps Lexe out is the image: nothing in it lets us see into a
      desktop. The report shows which image booted, not what that image does.
      {#if SOURCE_URL}
        Its source shows that, and step 3 below rebuilds the image from it.
      {:else}
        Its source will show that. It is not published yet, so until then that
        part rests on our word.
      {/if}
    </p>
    <p>
      Desktop mode applies to one boot. A public check cannot verify a
      reservation for your account. Your browser can still open a desktop
      on a legacy release without proof of a reservation.
    </p>
    <p>
      This is one host of each kind, checked once. Your own desktop's host is
      checked the same way when you open your desktop, before your browser
      sends it anything secret. And this page's code comes from our server: to
      rely on nothing of ours, run the check yourself, below.
    </p>
  </div>
</section>

<section aria-labelledby="yourself">
  <h2 id="yourself">Check it yourself</h2>
  <p class="narrow">
    <span class="mono">lexe-cloud-attest</span> is the tool this page's checker
    is built from. Run it on your own machine, on the evidence this page
    checked.
  </p>

  <h3>1. Download the evidence</h3>
  {#if evidences.length > 0}
    <p class="narrow">
      For each host: its report, the log's proof of its release, the
      revocations that came with it and Intel's collateral, one file each. The
      command below names the number this page made up and the SHA-256 of the
      certificate the host presented.
    </p>
    {#each evidences as { title, evidence } (evidence.kind)}
      <p class="files">
        <span>{title}:</span>
        {#each evidence.files as file (file.name)}
          <a class="mono" href={fileHref(file)} download={file.name}>
            {file.name}
          </a>
        {/each}
      </p>
    {/each}
  {:else if fake}
    <p class="notice narrow">
      This development server's evidence is fake, so there is nothing to check
      by hand.
    </p>
  {:else}
    <p class="muted">Once a host above has been checked, its evidence is here.</p>
  {/if}

  <h3>2. Check it with <span class="mono">lexe-cloud-attest</span></h3>
  <p class="narrow">
    {#if SOURCE_URL}
      Build the tool from the source, and take the log's policy from there
      too, not from this site.
    {:else}
      The source is not published yet, so for now neither the tool nor the
      log's policy can come from anywhere but Lexe. Once it is, these commands
      build the tool from it.
    {/if}
    The policy names the log and the keys you trust:
    <span class="mono">lexe-cloud/nix/hosts/{policy}</span>, where any change
    shows in the source's history. Its <span class="mono">log_name</span> must
    be the log's, the first line of the checkpoint in each proof file and on
    <Link href="/transparency">Transparency</Link>.
  </p>
  <pre class="code">{setupCommands(SOURCE_URL ?? "<source URL>", site.deployEnv)}</pre>
  <p>Then, where you saved the files:</p>
  {#each evidences as { evidence } (evidence.kind)}
    <pre class="code">{verifyCommand(evidence)}</pre>
  {:else}
    <pre class="code">{verifyCommand({
        kind: "desktops",
        nonce: "<nonce>",
        certSha256: "<certificate SHA-256>",
        files: [],
      })}</pre>
  {/each}
  <p class="narrow">
    It prints what it verified and exits 0 for a trusted host. Otherwise it
    names the check that failed and exits 1, or exits 2 if it could not check
    at all, as when a file is not what it expects. It fetches Intel's
    collateral itself; add
    <span class="mono nowrap">--collateral desktops-collateral.json</span>, or
    the key service host's, to use the one this page checked.
    To require proof of desktop mode for this boot, add
    <span class="mono">--desktop-mode</span> to the desktop command.
    Legacy releases fail that extra check.
  </p>

  <h3>3. Rebuild it yourself</h3>
  <p class="narrow">
    {#if SOURCE_URL}
      A release names the commit of the published source its image was built
      from, and the measurements a host booting it must show. That source is
      <a href={SOURCE_URL}>{SOURCE_URL}</a>. The build is reproducible: on any
      x86_64 Linux machine with Nix, check out that commit and build the
      release's manifest, then compare its
      <span class="mono">image_id</span>
      and <span class="mono">azure_cvm</span> with the release's on
      <Link href="/transparency">Transparency</Link>.
    {:else}
      A release names the commit its image was built from, and the
      measurements a host booting it must show. The source is not published
      yet. Once it is, anyone can check out that commit on an x86_64 Linux
      machine with Nix, build the release's manifest, and compare its
      <span class="mono">image_id</span>
      and <span class="mono">azure_cvm</span> with the release's on
      <Link href="/transparency">Transparency</Link>.
    {/if}
  </p>
  {#if anyBuilderBound}
    <p class="narrow">
      Releases before {FIRST_REPRODUCIBLE} differ in two ways. Each names a
      commit of Lexe's own repository, whose
      <span class="mono">public/</span> holds the same files. And no other
      machine has rebuilt any of them to the same image: from 0.0.5 on, a
      list of files in them was written in the order of the build machine's
      disk, and a machine of GitHub's built 0.0.34 to another image.
      {FIRST_REPRODUCIBLE} is the first that such a machine, one Lexe does
      not run, rebuilt to the same image.
    </p>
  {/if}
  <pre class="code">{checkout}nix build --print-out-paths 'path:.?dir=lexe-cloud#manifest'
jq '&lbrace;image_id, azure_cvm&rbrace;' result</pre>
  <p class="narrow">
    To check that the build is reproducible on your machine, rebuild it in
    place; <span class="mono">--rebuild</span> fails if any output differs.
  </p>
  <pre
    class="code">nix build --rebuild 'path:.?dir=lexe-cloud#nixosConfigurations.lexe-cloud-image.config.system.build.'&lbrace;initialRamdisk,intermediateImage,uki,image,azureImage&rbrace;</pre>
  <p class="narrow">
    The log itself is static files in the C2SP formats (tlog-tiles, signed
    notes, tlog-cosignature), served at its name, which Transparency links,
    the checkpoint first, which Go's <span class="mono">sumdb/note</span>
    and <span class="mono">sumdb/tlog</span> read.
    <span class="mono">lexe-cloud-attest verify --release-proof</span> checks a
    host's report against a release in it, as in step 2.
  </p>
</section>

<style>
  /* Commands wrap rather than scroll, so that a phone shows every character.
   * The wraps are only visual: a block copies out as it reads in the source. */
  pre.code {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  section h3 {
    margin: 1.5rem 0 0.5rem;
    font-size: 1rem;
  }

  .status-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem 1rem;
    margin-bottom: 1rem;
  }

  .status-row p {
    margin: 0;
    color: var(--lx-fg-secondary);
  }

  /* A host's files, wrapping between names, never within one. */
  .files {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    white-space: nowrap;
  }

  .nowrap {
    white-space: nowrap;
  }
</style>
