# lexe.cloud: the public, attestable part

Everything that ends up inside a lexe.cloud host image lives here, so that
users can rebuild and verify it: the NixOS image and modules, and the Rust
crates that run inside the image or verify it. The private side (control
plane, web client, ops, docs) is in `../../lexe-cloud/`.

- `core/`: `lexe-cloud-core`, the types shared by the host, the verifier
  and the control plane: ids, measurements, release manifest, attestation
  document, key derivation.
- `attest/`: `lexe-cloud-attest`, the verifier library and CLI.
- `hostd/`: `lexe-cloud-hostd`, the daemon in the image.
- `nix/`: the host image. `flake.nix` builds `lexe-cloud-host`, a NixOS host
  for a confidential VM that runs one NixOS container per tenant.

The crates form their own Cargo workspace with their own lockfile, separate
from the private one at the repo root, so an image builds from this
directory alone. `just lexe-cloud ai-rust-ci` from the repo root checks it.

- `nix/modules/azure.nix`: boot and networking on Azure, matching Lexe's
  Gen2 base image.
- `nix/modules/host.nix`: `lexe-cloud.tenants.<name>` becomes a container with
  its own uid range, veth, firewall, cgroup limits and LUKS home volume.
- `nix/modules/tenant.nix`: the lexe.cloud system inside each tenant (desktop, Chrome,
  tools). `nix/modules/lexe-bot.nix`: the lexe.bot profile, confidential inference
  (`claude-confidential`).
- `nix/modules/hostd.nix`: runs `lexe-cloud-hostd` and writes
  `/etc/lexe-cloud/release.json` from `lexe-cloud.release`.
- `nix/modules/debug-access.nix`: sshd on 22022 and the `deploy` user. Debug
  hosts only.
- `nix/hosts/lexe-cloud-host.nix`: the Azure test host and its tenants.
- `nix/pkgs/`: `tinfoil-proxy`, `maple-proxy`, `claude-code` (vendored from
  Max's dotfiles), the `lexe-cloud-tenant` CLI and `lexe-cloud-hostd`.

## Build and deploy

The test host is `agentvm-nixos-cvm` (10.3.1.7, no public IP), reached
through `agentvm-tdx-test`. Evaluate locally, build on the host:

```sh
export NIX_SSHOPTS="-p 22022 -J azureuser@104.42.47.113"
nix shell nixpkgs#nixos-rebuild-ng -c nixos-rebuild switch \
  --flake path:./public/lexe-cloud#lexe-cloud-host \
  --build-host deploy@10.3.1.7 --target-host deploy@10.3.1.7 \
  --sudo --use-substitutes
```

`path:` copies the directory as is: new files need not be committed, but a
Cargo `target/` in it is copied too, so build with `CARGO_TARGET_DIR` elsewhere.
`nix flake check path:./public/lexe-cloud` builds the host and checks formatting.

## hostd

`lexe-cloud-hostd` serves `GET /attest?nonce=<64 hex chars>` on
`https://<host>:7443`: an `AttestationDoc` (`core/src/attest.rs`) whose
evidence signs the nonce and the SHA-256 of the endpoint's certificate. The
certificate is self-signed, made at start, and its key never leaves memory,
so clients check the hash rather than a CA. On Azure the TD quote, HCL
report and AK certificate chain are fixed for a boot and read once at start
(vTPM NV indices, IMDS, and the intermediates in `hostd/azure-vtpm-ca.pem`),
kept in memory only; each request
gets a fresh `TPM2_Quote` over PCRs 4, 9 and 11, through `tpm2-tools` for
now. TPM or IMDS failures are 503s. `GET /health` returns the release.
Off a TEE, `--platform none` serves evidence that is fake on its face:

```sh
cargo run -p lexe-cloud-hostd -- --platform none --listen 127.0.0.1:7443 \
  --release-file <(echo '{"version": "0.0.0", "debug": true}')
curl -k "https://localhost:7443/attest?nonce=$(openssl rand -hex 32)"
```

## Tenants

Add `carol.uidBase = 262144;` (a fresh multiple of 65536; it also picks the
tenant's subnet, here 10.231.4.0/24) under `lexe-cloud.tenants` in
`nix/hosts/lexe-cloud-host.nix` and deploy. Then, on the host:

```sh
sudo lexe-cloud-tenant start carol    # creates the home volume on first start
sudo lexe-cloud-tenant run carol --uid=agent -- id
lexe-cloud-tenant ip carol
sudo lexe-cloud-tenant stop carol     # also closes the home volume
```

To view a desktop from your machine: `lexe-cloud/ops/desktop-tunnel.sh alice` (set
`SSH_OPTS` for your keys), then <http://localhost:6080/vnc.html?autoconnect=1&resize=scale>.
Without the script, tunnel by hand (a tenant at uid base `n * 65536` lives
at `10.231.<n>.2`, so alice is `10.231.2.2`, nicole `10.231.4.2`):

```sh
ssh -N -o ExitOnForwardFailure=yes -p 22022 -J azureuser@104.42.47.113 \
  -L 6080:10.231.4.2:6080 deploy@10.3.1.7
```
For the agent stack, put `TINFOIL_API_KEY=...` in the tenant's
`/home/agent/env/sensitive.sh`; the router starts when the file changes.

## Verify a host

`lexe-cloud-attest` checks a host's attestation document against a release
manifest: the TD quote against Intel's root, the vTPM AK certificate against
Microsoft's (the proof of cloud), and the AK-signed TPM quote over the nonce
and PCRs 4, 9, 11.

```sh
cargo run -p lexe-cloud-attest -- inspect doc.json
cargo run -p lexe-cloud-attest -- verify doc.json --nonce <hex> \
  --tls-cert <sha256 hex> --manifest releases.json [--allow-debug]
```

`verify` fetches the TD quote's collateral from Intel PCS unless given
`--collateral` (written by `fetch-collateral`), and exits 0 for a trusted
host, or 1 naming the failed check.

## Notes

Findings from bringing this up on `agentvm-nixos-cvm` (Standard_DC2es_v6,
TDX) on 2026-11-06, in addition to the shell prototype's:

- `privateUsers = <uid base>` alone leaves the container's root directory
  unwritable to container root: nspawn only defaults to mapping ownership
  for `pick`, and the NixOS module passes no `--private-users-ownership`.
  `host.nix` adds `=map`. With `map`, files on disk keep unshifted ids
  (tenant root's files are host uid 0), so `/var/lib/nixos-containers` is
  0700. nspawn still creates bind-mount parents (`/home`, `/nix/var/nix`)
  as the shifted uid, which the map shows as `nobody` (tenant root could not
  `useradd -m`), so the container unit pre-creates them as root.
- NixOS containers address the veth statically: the container's `host0` is
  renamed `eth0`, and the host runs no DHCP server. Each tenant's /24 is
  derived from its uid base. The copied `/etc/resolv.conf` points at the
  host's resolved stub, which is unreachable from the tenant, so tenants
  run their own resolved against Azure's resolver.
- nftables matches interfaces with `ve-*`; iptables' `ve-+` matches
  nothing. The policy is stricter than the prototype's, which let tenants
  reach the host's own sshd (through their gateway address) and every
  other VM in the VNet. Now only the internet and DNS are reachable.
  Probed: bob, the host's sshd via either gateway, 10.3.1.4, IMDS and the
  wire server time out; DNS and HTTPS work.
- nixpkgs' `azure-common.nix` turns on cloud-init, so `azure.nix` mirrors
  Lexe's waagent-only profile instead. waagent's run-command runs anything
  an Azure RBAC holder sends as root (it is how this VM was first keyed),
  so a production image must disable extensions.
- The base image's OS disk was a 3 GB copy of the image; it was grown to
  64 GB (deallocate, `az disk update --size-gb`), and growpart plus ext4
  autoResize took it from there.
- `systemd-run -M <tenant>` resolves commands with the container PID 1's
  PATH, which on NixOS has no system profile; `lexe-cloud-tenant run` sets
  `ExecSearchPath`.
- A switch that changed the home-volume unit restarted it and, through
  `Requires=`, stopped every tenant. Home units now have
  `restartIfChanged = false`. Containers without `autoStart` are never
  restarted by a switch, so tenant config changes apply on the next
  `lexe-cloud-tenant stop/start`.
- Chrome's own sandbox works in a tenant: renderers run in a nested user
  namespace and their own PID namespaces with seccomp. `--no-sandbox`
  only stays until the desktop is tried without it.
- The agent's freedom: `nix shell nixpkgs#sl` and `nix profile add` work
  through the host's nix-daemon (the first `nix shell` takes 40 s, mostly
  unpacking nixpkgs). nix-ld runs generic binaries (`rustup-init` ran).
  gcc links against system openssl via `pkg-config`. But the daemon
  records a tenant's profile as a GC root at its in-tenant path
  (`/home/agent/...`), which the host can't resolve, and all tenants share
  that path, so a host GC would delete agent-installed packages. The host
  enables no automatic GC; a per-tenant store or a store overlay would fix
  it.
- `dmesg` is denied to tenant root. The prototype's probe
  (`dmesg | head -1`) reports `head`'s status, so it says "allowed" either
  way. Under systemd 260's nspawn, tenant root may also not write
  `kernel.pid_max`. It may mount tmpfs, create nested user namespaces and
  add links in its own network namespace.
- LUKS volumes use PBKDF2 with 1000 iterations, since the key is 512
  random bits; argon2id would spend seconds and up to 1 GiB per open.
  Creating an 8 GB volume and booting a tenant takes 3.6 s, and a later
  start 1.9 to 2.9 s. The idmapped home shows as uid 1000 on the host,
  which is `deploy` here; the tenants directory is 0700.
- A reboot comes back in 14 s on the new generation (kernel 6.18.59, TDX
  active). Tenants don't autostart.
- The first deploy took about 25 minutes: 10 copying 6,300 `.drv` files
  through the jump host, about 8 compiling `maple-proxy` on 2 vCPUs, and
  the rest substituting 2 GiB. Incremental deploys take 20 s. Chrome is
  unfree, so it is not in cache.nixos.org and is fetched from
  dl.google.com, which drops old versions; pin or cache it before relying
  on rebuilds.
