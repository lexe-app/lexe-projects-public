# lexe.cloud

lexe.cloud is a confidential desktop in the cloud, on Intel TDX,
that only its user can see into. This directory holds the code a
lexe.cloud host proves it is running, the code that checks the proof, and
the site, whose pages run that check in a browser. It is public so that
anyone can read it, rebuild it and verify a host against it. The control
plane and the operations docs are private.

A host is a confidential VM on Azure. It runs each user's desktop in a
NixOS *container* of its own. hostd, the daemon in the host's
image, provisions containers and answers clients.

## What a host proves

- Every host boots one measured image. The firmware boots a unified kernel
  image (UKI: kernel, initrd and command line in one EFI binary). Its
  command line holds the root hash of the read-only `/nix/store`, which the
  kernel checks on every read (dm-verity). On Azure, the vTPM's PCRs 4, 9
  and 11 (measurement registers) measure the UKI, its command line and
  initrd, and its boot, pinning the whole OS.
- hostd answers a nonce with a report: a TDX quote, chained to Intel's
  root; the vTPM's attestation key certificate, chained to Microsoft's,
  proving the host runs in Azure; and that key's TPM quote over PCRs 4, 8,
  9 and 11, the nonce and the hash of hostd's TLS certificate.
  Images enforcing admission also quote PCR 14 for the container mode
  and PCR 13 for the first authorized desktop wake of this boot.
- A release log names each image, and a client trusts only an image that
  is in it. The log is built for independent witnesses to cosign, so that
  Lexe cannot show one user a release that others do not see. No witness
  cosigns it yet: each policy's `witness_threshold` is 0.
- A client verifies a host's report against a trusted release before it
  sends the user's secret, then talks to it only over TLS pinned to the
  certificate the report names.
- A user's root secret never leaves their client. A host gets a host
  secret derived from it, which cannot sign as the user; the keys of the
  container's encrypted disks derive from that and exist only in memory
  while it runs.
- A user may leave their host secret with a KMS host, which runs no
  containers, so their desktop can wake unattended; it releases the secret
  only to a host it has verified, for that desktop. A host records its
  role in PCR 8 until it reboots, and a client trusts a KMS host only if
  its quote shows that role. A reboot leaves a host nothing it can read:
  `/` is in memory, and `/var` is encrypted under a key made at each boot.

## Guide to this directory

- `core/`: `lexe-cloud-core`, the types shared by the host, the verifiers
  and the control plane: ids, measurements, the release manifest and log,
  the report, hostd's API, key derivation, and the messages of
  provisioning, desktop sessions and the KMS.
- `attest/`: `lexe-cloud-attest`, the verifier, as a library and a CLI.
- `browser/`: `lexe-cloud-browser`, which drives a machine's browser.
- `hostd/`: `lexe-cloud-hostd`, the daemon in the image.
- `client/`: `lexe-cloud-client`, which verifies a host before it talks to
  its hostd, and the `lexe-cloud` CLI.
- `log/`: `lexe-cloud-log`, which publishes the release log and audits
  the KMS log.
- `wasm/`: `lexe-cloud-wasm`, the verifier built for the web client, with
  the client's side of provisioning and of the KMS.
- `frontend/`: the site: the landing page, the app that opens a desktop
  in a browser, `/verify` and the admin page. `src/lib/desktop/` checks a
  host with `wasm/`'s verifier, agrees a session with it and seals the
  desktop's stream; `src/lib/verify/` is `/verify`'s check.
- `nix/`: the host and its image: NixOS modules (`modules/`), packages
  (`pkgs/`), the host's configuration and each environment's log policy
  (`hosts/`), and tests that run on VMs (`tests/`).
- `flake.nix`: builds the host, its measured image, the image's
  manifest, and each environment's site.

The crates are in the repository's one Cargo workspace (`../Cargo.toml`)
with lexe.bot's, under its own lockfile, so that the image builds from this
repository alone.

lexe.bot's `lexebot` relies on the promises at the top of
`lexe-cloud-browser`'s docs, so a change that touches one needs lexe.bot's
reading. `lexebot`'s release must stay reproducible from this repository
alone.

## Verify a host

`lexe-cloud-attest` checks a host's report: the TDX quote against Intel's
root, the attestation key's certificate against Microsoft's, and the TPM
quote that key signed over the nonce and PCRs 4, 8, 9 and 11. PCRs 4, 9
and 11 must be those of a trusted release; PCR 8 records the host's role,
which `--kms-host` requires to be a KMS host's. These checks alone do
not establish that a desktop is reserved for one account. That requires
a trusted enforcing release and a match on both the quoted desktop mode
and the expected wake, including its owner.

hostd serves a report for a nonce at `/attest?nonce=<hex>`. From this
directory, with a report in `doc.json`:

```sh
cargo run -p lexe-cloud-attest -- inspect doc.json
cargo run -p lexe-cloud-attest -- verify doc.json --nonce <hex> \
  --tls-cert <sha256 hex> --manifest releases.json [--allow-debug] [--kms-host]
```

`inspect` prints every field of a report, unverified. `--tls-cert` is the
SHA-256 of the DER certificate the host presented when it served the
report. `verify` trusts the newest two releases in a release manifest.
Instead of `--manifest`,
`--release-proof proof.json --log-policy policy.json [--revocations
revocations.json]` trusts the release the host proves is in the release
log (see "The release log"). `verify` fetches the TDX quote's collateral
from Intel's PCS unless given `--collateral` (written by
`fetch-collateral`). It exits 0 for a trusted host, and prints the release,
its image id and commit, the measurements and the TDX TCB status; 1,
naming the failed check, for an untrusted one; or 2 on any other error.

The `lexe-cloud` CLI does the same before every command it sends a host:
it fetches a report for a fresh nonce over TLS that records the
certificate the host presents, verifies it as `verify` does, and then
talks to the host only over TLS pinned to that certificate.

## Reproduce the image

You need an x86_64-linux machine with Nix. macOS cannot build the image.
A release's manifest names the git commit it was built from (`revision`).
At that commit, from the repository's root, the directory that holds
`lexe-cloud/` and `lexe-bot/`:

```sh
nix build 'path:.?dir=lexe-cloud#manifest'
jq '{version, image_id, azure_cvm}' result
```

`image_id` is the SHA-256 of the UKI, and `azure_cvm` its PCRs as
predicted for an Azure confidential VM. The image is the release when both
match those in the release's entry in the log (see "The release log").
`revision` is `dirty` unless built from a clean checkout, and a `path:`
build is never clean.

The flake's other outputs are `image-azure`, `lexe-cloud.vhd`, the disk
for an Azure confidential VM, and `image-efi`, `lexe-cloud.efi`, the UKI
alone. These build staging's image, which trusts staging's release log.
Another environment's outputs take its name as a suffix (`-prod`), once
its log policy is committed, and `-debug` builds staging's debug image,
which adds operator SSH and which no log trusts.

`lexebot`, lexe.bot's agent in the image, is built from `../lexe-bot`, so
the flake's source is the repository root, the whole workspace. `path:`
copies the directory as is: new files need not be committed, but a Cargo
`target/` in it is copied too, so build with `CARGO_TARGET_DIR` elsewhere.

To check that a build is reproducible, rebuild it in place; `--rebuild`
fails if any output differs. On another machine, compare `sha256sum`s.

```sh
nix build --rebuild 'path:.?dir=lexe-cloud#nixosConfigurations.lexe-cloud-image.config.system.build.'{initialRamdisk,intermediateImage,uki,image,azureImage}
```

## The release log

The release log follows C2SP's transparency log specifications; the
formats are defined in `core/src/log.rs`, `attest/src/log.rs` verifies
them and `lexe-cloud-log` publishes them.

- The log is a directory of static files ([tlog-tiles]) that any CDN
  serves: `checkpoint`, a [checkpoint] signed by the log key and cosigned
  by witnesses ([tlog-cosignature], Ed25519); `tile/<L>/<N>`, the RFC 6962
  Merkle tree; `tile/entries/<N>`, the entries. Go's `sumdb/note` and
  `sumdb/tlog` read it.
- An entry is a [signed note] whose text is one line of JSON: a release
  (`version` and the manifest's `image`) or a revocation (`image_id` and
  `reason`), with `published_at`. The release key signs it as
  `lexe.cloud/release`. Versions increase along the log.
- A client accepts a release proof when the release key signed the entry,
  the entry is in a checkpoint the log key signed, `witness_threshold` of
  its witnesses cosigned that checkpoint, the image is not debug, no proven
  revocation names it, and it is not older than the client's floor: the
  newest release, and the largest checkpoint, it accepted before. `verify`
  prints the new floor to keep.

When signing, pass `--expected-image-id <sha256>` to `lexe-cloud-log append`
to check the manifest against an independent rebuild. A mismatch stops
the command before it reads either key.

A client trusts one log, by its `policy.json`. Each environment's image
carries its log's policy, `nix/hosts/<env>-log-policy.json`, by which its
KMS trusts hosts:

```json
{
  "log_name": "app.lexe.cloud/releases",
  "log_key": "<hex>",
  "release_key": "<hex>",
  "witness_keys": [{ "name": "witness.example/w1", "key": "<hex>" }],
  "witness_threshold": 1,
  "floor": null
}
```

To check a copy of the log against a policy (its name, its checkpoint's
signature by the policy's log key, and its tiles), and to take from it a
release's proof and the revocations for `verify`:

```sh
cargo run -p lexe-cloud-log -- check site --policy policy.json
cargo run -p lexe-cloud-log -- bundle site 0.1.0 > proof.json
cargo run -p lexe-cloud-log -- revocations site > revocations.json
```

[tlog-tiles]: https://c2sp.org/tlog-tiles
[checkpoint]: https://c2sp.org/tlog-checkpoint
[tlog-cosignature]: https://c2sp.org/tlog-cosignature
[signed note]: https://c2sp.org/signed-note

## The KMS log

The control plane keeps a second log of the same format, the KMS log, at
`/kms-log/` beside the release log, signed by a key of its own
(`core/src/kms_log.rs`). It records each host it verified as a KMS host,
by the hash of the report it verified, served at
`/kms-log/reports/<sha256>`, and each handoff of the cached keys from one
KMS host to the next, as the old host signed it. To audit it against each
environment's `nix/hosts/<env>-kms-log-policy.json`:

```sh
cargo run -p lexe-cloud-log -- audit https://app.lexe.cloud/kms-log \
  --kms-policy kms-log-policy.json \
  --release-log https://app.lexe.cloud/releases --release-policy policy.json
```

The audit verifies each report, with the Intel collateral it carries, as a
KMS host's on a release the release log had published and not revoked when
the host was recorded, and checks that the handoffs form one chain. It
prints each failure and note, and exits 1 if anything failed. `--since`
takes a checkpoint kept from an earlier audit, which the log must extend.

## The site

`just frontend-ci` builds the site to `frontend/out/` from a clean install,
then lints, type-checks and tests it. It needs Node 22 or later, and what
`wasm-build` needs: rustup, Nix and jq. The site trusts the release log
whose policy is built into it: staging's, unless `LEXE_CLOUD_LOG_POLICY`
names another, as `nix/hosts/prod-log-policy.json`.

A browser runs the code its server sends at each visit. To check that a
server sends this source's build, check out the commit with the source
tree the server names, build the site on x86_64-linux, and compare each
file the server sends with yours. In a clone of this repository, for
app.lexe.cloud:

```sh
url=https://app.lexe.cloud
tree=$(curl -fsS "$url/api/v1/site" | jq -r .source_tree)
git checkout --detach "$(git log --format='%H %T' origin/master |
  awk -v t="$tree" '$2 == t { print $1; exit }')"
[ "$(git rev-parse 'HEAD^{tree}')" = "$tree" ] && echo "Same source"
nix build 'path:.?dir=lexe-cloud#lexe-cloud-frontend-prod'
cd result && find . -type f | sort | while read -r f; do
  p=${f#.}; [ "$p" = /landing.html ] && p=/
  echo "$(curl -fsS "$url$p" | sha256sum | cut -d ' ' -f 1)  $f"
done | sha256sum -c
```

`source_tree` is the git tree id of the source the server was built from.
`Same source` says you hold it, and each file the server sends as built
prints `OK`. If `Same source` doesn't print, stop there: an older server
names no tree, and one built from unpublished source names a tree no
commit here has. The server sends `landing.html` at `/`.
`lexe-cloud-frontend` is staging's site. This checks what the server
sends now; the `lexe-cloud` CLI makes a page's checks from a binary you
build yourself.

## Development

From this directory, `just ai-rust-ci` runs `cargo check`, rustfmt (on
`nightly-2025-10-16`), rustdoc and clippy on lexe.cloud's crates, and
`just cargo-test` their tests. `just wasm-build <dir>` builds the web
client's verifier. On x86_64-linux, from the repository's root,
`nix flake check 'path:.?dir=lexe-cloud'` builds the host and runs the
flake's checks, VM tests and formatting among them.

All files here are licensed as the rest of this repository: see
[`../README.md`](../README.md#license) and [`../LICENSE.md`](../LICENSE.md).
