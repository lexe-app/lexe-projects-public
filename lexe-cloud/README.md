# lexe.cloud: the public, attestable part

Everything that ends up inside a lexe.cloud host image lives here, so that
users can rebuild and verify it: the NixOS image and modules, and the Rust
crates that run inside the image or verify it. The private side (control
plane, web client, ops, docs) is in `../../lexe-cloud/`.

- `core/`: `lexe-cloud-core`, the types shared by the host, the verifier
  and the control plane: ids, measurements, release manifest, attestation
  document, key derivation (see "Keys"), and the key service's messages
  (see "The key service").
- `attest/`: `lexe-cloud-attest`, the verifier library and CLI.
- `hostd/`: `lexe-cloud-hostd`, the daemon in the image.
- `client/`: `lexe-cloud-client`, which verifies a host and then talks to its
  hostd, and the `lexe-cloud` CLI.
- `log/`: `lexe-cloud-log`, which publishes the release log (see "Releases").
- `wasm/`: `lexe-cloud-wasm`, the verifier built for the web client, which
  also seals the host secret for a host it verified (see "Desktop sessions"
  and "Provisioning from the browser"), and deposits it with a key host it
  verified (see "The key service").
- `nix/`: the host image. `flake.nix` builds `lexe-cloud-host`, a NixOS host
  for a confidential VM that runs one NixOS container per tenant, and the
  measured image of that host (see "Building the image").

The crates form their own Cargo workspace with their own lockfile, separate
from the private one at the repo root, so an image builds from this
directory alone. `just lexe-cloud public ai-rust-ci` from the repo root checks it.

- `nix/modules/azure.nix`: boot and networking on Azure, for any disk layout.
- `nix/modules/image.nix`: the measured image: a UKI and a dm-verity erofs
  `/nix/store`, `/` on tmpfs, `/var` created on first boot.
- `nix/modules/base-disk.nix`: the mutable layout of Lexe's Gen2 base image,
  for a machine switched in place onto it, as lexe.cloud's control VMs are.
- `nix/modules/host.nix`: `lexe-cloud.tenantSlots.<slot>` becomes a container
  with its own uid range, veth, egress policy, ceilings on bandwidth and new
  connections, and cgroup limits, which hostd starts for a provisioned
  tenant, and
  `lexe-cloud.tenantServices.<name>` a template unit that hostd starts for
  a tenant that asks for it (see "Tenant services").
- `nix/modules/warm-store.nix`: once hostd answers, reads what a tenant's
  start reads from the store into the page cache, so that a new host's
  first desktop doesn't wait on cold reads from the OS disk.
- `nix/modules/tenant.nix`: the lexe.cloud system inside each tenant (desktop, Brave,
  tools). `nix/modules/lexe-bot.nix`: the lexe.bot profile, confidential inference
  (`claude-confidential`).
- `nix/modules/lexebot.nix`: lexe.bot's home, `lexebot`: the tenant service
  `lexe-bot`, its tool server in each tenant, and the provider proxy on the
  host (see "lexe.bot's home").
- `nix/modules/hostd.nix`: runs `lexe-cloud-hostd` as root and writes
  `/etc/lexe-cloud/release.json` from `lexe-cloud.release`, and
  `/etc/lexe-cloud/key-service.json` from `lexe-cloud.keyService` (see "The
  key service").
- `nix/modules/debug-access.nix`: sshd on 22022 and the `deploy` user. Debug
  hosts only.
- `nix/hosts/lexe-cloud-host.nix`: the host and its tenant slots, and
  `<env>-log-policy.json`, each environment's log, which its image's key
  service trusts (see "The key service").
- `nix/pkgs/`: `tinfoil-proxy`, `maple-proxy`, `claude-code` (vendored from
  Max's dotfiles), the `lexe-cloud-tenant` CLI, `lexe-cloud-hostd`,
  `lexe-cloud-measure`, which predicts a UKI's Azure PCRs, and `lexebot`, from
  lexe.bot's public workspace beside this one (`../lexe-bot`).
- `nix/tests/tenant-service.nix`: two slots' instances of a tenant service
  at once, on a VM (see "Tenant services").
  `nix/tests/lexebot-network.nix`: who reaches a tenant's tool server and the
  provider proxy, on a VM (see "lexe.bot's home").
  `nix/tests/tenant-boot.nix`: a tenant's container started and stopped
  as hostd does, on a VM (see "Provisioning").
  `nix/tests/tenant-egress.nix`: what a tenant reaches through its host,
  on VMs, by the probes of `nix/tests/egress-probes.sh` (see "Tenants").
  `nix/tests/lexe-bot-ports.nix`: the lexe.bot profile's ports refuse what
  a web page could send them, on a VM (see "lexe.bot's home").

## Build

`nix flake check 'path:./public?dir=lexe-cloud'` builds the host and checks
formatting. `lexebot` is built from `../lexe-bot`, so the flake's source is
`public/`, both workspaces. `path:` copies the directory as is: new files
need not be committed, but a Cargo `target/` in it is copied too, so build
with `CARGO_TARGET_DIR` elsewhere.

## Building the image

`nix/modules/image.nix` turns the host above into a measured image. The
firmware boots a UKI (systemd-stub, kernel, initrd, command line) straight
from the ESP, with no boot loader, and `/nix/store` is an erofs partition
under dm-verity whose root hash is on the command line. On an Azure CVM,
vTPM PCR 4 is the UKI's Authenticode hash, PCR 9 the command line and
initrd as the kernel receives them, and PCR 11 the UKI's sections plus
systemd's boot phases; together they pin the whole OS. `/` is a tmpfs, and
`/var`, created in the disk's free space on first boot, is the only
persistent writable filesystem.

| Output (`x86_64-linux`) | What |
|---|---|
| `image-azure` | `lexe-cloud.vhd`: a fixed VHD for a Gen2 CVM, Secure Boot off, vTPM on |
| `image-efi` | `lexe-cloud.efi`: the UKI alone, for direct TD boot |
| `manifest` | the `ImageRelease` (`core/src/release.rs`): `image_id` is the UKI's SHA-256, `azure_cvm` its predicted PCRs, `revision` the git commit (`dirty` unless built from a clean checkout); and `version`, the release the image claims (`lexe-cloud.release.version`) |
| `*-prod` | the same for prod's image, which trusts prod's log; the outputs above are staging's (see "The key service") |
| `*-debug` | the same for staging's debug image, which adds `debug-access.nix` and nothing else |
| `checks.x86_64-linux.image` | builds staging's and the debug image, checks each manifest against the UKI on its ESP |

Build on an x86_64-linux machine such as `lexe-dev-hetzner` (the Mac
cannot); unprivileged user namespaces are not needed:

```sh
rsync -a --delete --exclude=target public/ dev@167.235.130.194:lexe-cloud-image/
ssh dev@167.235.130.194 'bash -lc "cd lexe-cloud-image && nix build --print-out-paths path:.?dir=lexe-cloud#image-azure path:.?dir=lexe-cloud#manifest"'
```

To check that a build is reproducible, rebuild it in place; `--rebuild`
fails if any output differs. On another machine, compare `sha256sum`s.

```sh
nix build --rebuild path:.?dir=lexe-cloud#nixosConfigurations.lexe-cloud-image.config.system.build.{initialRamdisk,intermediateImage,uki,image,azureImage}
```

To boot it on Azure, upload the VHD into a standard disk (Azure takes
direct uploads only for those), copy that into a confidential OS disk
grown to make room for `/var`, and create the VM. Run `azcopy` where the
VHD is; the SAS grants write access to that one disk for an hour.

```sh
g=lexe-cloud-staging-fleet vhd=/nix/store/...-lexe-cloud-azure/lexe-cloud.vhd
az disk create -g $g -n img-upload --upload-type Upload \
  --upload-size-bytes $(stat -c %s $vhd) --sku StandardSSD_LRS \
  --os-type Linux --hyper-v-generation V2
sas=$(az disk grant-access -g $g -n img-upload --access-level Write \
  --duration-in-seconds 3600 --query accessSAS -o tsv)
azcopy copy $vhd "$sas" --blob-type PageBlob
az disk revoke-access -g $g -n img-upload
az disk create -g $g -n img-os --source img-upload --size-gb 64 \
  --sku Premium_LRS --os-type Linux --hyper-v-generation V2 \
  --security-type ConfidentialVM_VMGuestStateOnlyEncryptedWithPlatformKey
az vm create -g $g -n lexe-cloud-img-test --size Standard_DC2es_v6 \
  --attach-os-disk img-os --os-type linux --security-type ConfidentialVM \
  --os-disk-security-encryption-type VMGuestStateOnly \
  --enable-secure-boot false --enable-vtpm true --public-ip-address "" --nsg "" \
  --subnet "$(az network vnet subnet show -g lexe-cloud-staging --vnet-name lexe-cloud-staging-vnet -n hosts --query id -o tsv)"
# Boot diagnostics apply from the next boot.
az vm boot-diagnostics enable -g $g -n lexe-cloud-img-test
az vm restart -g $g -n lexe-cloud-img-test
```

The image prints its UKI's SHA-256 and live PCR 4, 9 and 11 on the serial
console, so the comparison needs no login:

```sh
az vm boot-diagnostics get-boot-log -g $g -n lexe-cloud-img-test | jq -r . | grep -a 'lexe-cloud:'
jq '{image_id, azure_cvm}' result    # the manifest
```

The debug image also takes SSH on 22022 as `deploy`, where its network lets
it; its event logs are `/sys/kernel/security/tpm0/binary_bios_measurements`
(firmware, kernel stub) and `/run/log/systemd/tpm2-measure.log` (systemd).

Things that matter for the prediction (`nix/pkgs/lexe-cloud-measure`):

- systemd-stub 260 hands the kernel `.initrd` followed by a cpio of `.osrel`
  (`/.extra/os-release`), and PCR 9 measures that whole initrd.
- systemd-tpm2-setup measures the anchoring of NvPCRs into PCR 9 with a
  per-VM secret, so the image masks every NvPCR; `measurements` fails if
  systemd ships one that is not masked.
- The predictor refuses UKIs with sections it does not model (`.ucode`,
  `.pcrpkey`, profiles and others).

What the image gives up against a host switched in place: tenants have no
`nix shell` or `nix profile`, since the host has no Nix daemon and no
writable store, and waagent extensions (`az vm run-command`) are off. `/var`
is neither encrypted nor measured, so it holds tenant data only as
ciphertext: instance volumes are LUKS2 files whose keys exist only while
their tenants run (see "Storage"), the host dumps no cores, and its
journal stays in memory.

## hostd

`lexe-cloud-hostd` serves the hostd API (`core/src/hostd_api.rs`) as JSON
on `https://<host>:7443`:

- `GET /attest?nonce=<64 hex chars>`: an `AttestationDoc`
  (`core/src/attest.rs`) whose evidence signs the nonce and the SHA-256 of
  the endpoint's certificate.
- `POST /provision`: provisions a tenant with the user's host secret `H`
  and its owner, and its tenant service if it asks for one (see "Keys",
  "Provisioning" and "Tenant services"); idempotent for a running tenant
  (see "Provisioning"). A wrong `H` is a 403. By default it answers once the tenant's desktop
  accepts connections or the tenant fails; with `wait: "claimed"`, once the
  tenant has its slot and its service has started. Either way it finishes
  even if its client goes.
- `POST /provision/key` and `POST /provision/sealed`: the same, for a
  client that reaches hostd through the control plane's relay, with the
  request sealed to a key hostd signed (see "Provisioning from the
  browser").
- `GET /tenants/<tenant_id>`: the tenant's ids, slot, service, if any, with
  whether it runs, and state: `waiting_for_disk` (while its container
  boots), `starting` (its home and desktop), `running`, or `failed` with a
  `message`. Tenant ids are new at every wake, so the id is what it takes.
  It takes one request at a time, with four waiting, as the `/provision`
  routes do.
- `GET /tenants` with `Authorization: Bearer <token>`: every tenant, as
  `GET /tenants/<tenant_id>` gives each.
- `POST /tenants/<tenant_id>/sleep` with the same token: stops the
  tenant's service and then the tenant, and closes its volumes.
- `GET /load` with the same token: the host's CPU time, busy and in all,
  and memory, from `/proc`, and each running slot's CPU time and memory,
  from its container's cgroup
  (`/sys/fs/cgroup/machine.slice/container@<slot>.service`), and how many
  bytes it has sent, as the host's end of its veth received them
  (`/sys/class/net/ve-<slot>/statistics/rx_bytes`): how much each tenant
  sent, its desktop stream included, never what or to whom. CPU times only
  grow, so a reader takes rates between two reports; the bytes sent grow
  too, from zero at each start of the container.
- `POST /session`, `GET /tenants/<tenant_id>/desktop?session=<id>` and
  `GET /tenants/<tenant_id>/audio?session=<id>`: a tenant's desktop and its
  sound, for its owner (see "Desktop sessions").
- `POST /keys/deposit/key`, `POST /keys/deposit` and `POST /keys/records`,
  for a user's client, and `POST /keys/release/begin` and `POST
  /keys/release`, for the control plane: the key service, on a host whose
  image names a release log for it, and else 404 `NoKeyService` (see "The
  key service"). A host that runs tenants takes and gives nothing there,
  and one that holds deposits provisions no tenant.
- `POST /keys/handoff/begin` and `POST /keys/handoff` on a key host, and
  `POST /keys/takeover/begin`, `POST /keys/takeover/key` and `POST
  /keys/takeover` on the one that replaces it, each with the control
  plane's token: the key service's move to a new host. `POST
  /keys/forget`, with the same token: drop deleted desktops' deposits. `GET
  /keys/handoffs`: the moves that led to this host.
- `GET /health`: the release.

Errors answer `{ code, msg }`, as lexe-api's `ErrorResponse` does, with
`code` a `HostdErrorKind` (`core/src/hostd_api.rs`): lexe-api's common
kinds keep their codes, and hostd's own start at 200.

The control token is the control plane's. hostd reads it at start from
`--control-token-file`, or else, on Azure, from the VM's user data, where
the control plane puts it; without one, nothing may list or sleep tenants,
read the load, or move the key service.

The certificate is self-signed, made at start, and its key never leaves
memory, so clients check the hash rather than a CA.
On Azure the TD quote, HCL report and AK certificate chain are fixed for a
boot and read once at start (vTPM NV indices, IMDS, and the intermediates
in `hostd/azure-vtpm-ca.pem`), kept in memory only; each request gets a
fresh `TPM2_Quote` over PCRs 4, 9 and 11, through `tpm2-tools` for now.
TPM or IMDS failures are 503s. Quotes are made one at a time, and `/attest`
answers 503 `AtCapacity` at once while four more requests wait for the TPM,
rather than queueing without bound. Each of the `/provision` routes does
the same while four wait beyond those in progress, one for each slot of a
shared host. `/provision/key` takes one request at a time, and
`/provision` and `/provision/sealed` four, as each may wait minutes for
its tenant's data disk.

hostd runs as root, since it opens LUKS volumes, mounts them where the
containers see them and starts the containers; its mounts must land in the
host's mount namespace, so the unit keeps only the hardening that needs no
namespace of its own (`nix/modules/hostd.nix` lists what went). Nothing
outlives it: at start it stops whatever a previous run left in the slots,
services included, and deletes the instance volumes, and when it stops it
sleeps every tenant. A slot that fails to stop at start is logged and
passed over, and stopped again before it is used. A tenant service's unit
is bound to hostd's, so it stops with hostd, even if hostd crashes.
A host switched in place has no user data, so
`lexe-cloud.hostd.controlTokenFile` makes it a random control token at
first start, in `/var/lib/lexe-cloud/control-token`.

Off a TEE, `--platform none` serves evidence that is fake on its face,
tenants that exist only in memory (a data disk then opens only with the
`H` that first provisioned it), one VNC server, `--fake-desktop`
(default `127.0.0.1:5901`), as every tenant's desktop, one sound encoder,
`--fake-audio` (default `127.0.0.1:5902`), as every tenant's sound, and
tenant services that are commands it runs itself (see "Tenant services"):

```sh
cargo run -p lexe-cloud-hostd -- --platform none --listen 127.0.0.1:7443 \
  --slot slot1 --release-file <(echo '{"version": "0.0.0", "debug": true}')
curl -k "https://localhost:7443/attest?nonce=$(openssl rand -hex 32)"
```

## Keys

A user's root secret `R` never leaves their client. A host gets the host
secret `H`, which derives from `R` but derives no key that signs as the
user (`core/src/keys.rs`):

```
R                     the user's root secret
├─ user key pair      signs as the user; its public key is the account
└─ H                  the host secret, provisioned at every wake
   ├─ data disk key   for each data disk id
   ├─ instance key    for each instance id
   └─ service secret  for each tenant service, by name
```

Each is HKDF-SHA256 under its parent's salt, `LEXE-REALM::RootSecret` or
`LEXE-REALM::HostSecret` zero-padded to 32 bytes, with the info `user key
pair`, `host secret`, `data disk || id`, `instance || id` or `service ||
name`. None may ever change: disks would no longer open, and accounts
would be lost. A provision request carries `H` and the tenant's owner,
the user key of the same `R`, both of which its client derives; hostd
never sees `R`.

## Provisioning

A provision request names the tenant's ids, its owner and `H` (see
"Keys"), whether its data disk has been provisioned before
(`expect_existing`), its tenant service, if any (see "Tenant services"),
and how long to wait before hostd answers (`wait`). hostd provisions the
tenant in steps, which `GET /tenants/<tenant_id>` shows:

1. It claims a free slot for the tenant (`waiting_for_disk`), stops
   whatever a failed tenant left there, and starts the tenant's service.
2. It waits for the tenant's data disk to be attached (see "Storage").
   Azure attaches a disk in seconds, but the control plane waits up to 10
   minutes for an Azure operation, so hostd waits as long. A client may
   thus provision as soon as its tenant is placed on a host, while the
   disk attaches, and the service runs before the desktop can. Meanwhile
   it opens the tenant's instance volume, made first if the host has none
   for the instance yet, and starts the container on it, which boots as
   far as it does without its home.
3. It opens the data disk, or formats it if it is new, and brings it into
   the container as its home (`starting`), which then boots the rest of
   the way. The tenant runs once its desktop accepts connections, within a
   minute (`running`).

A tenant that fails at any step keeps its slot, `failed` with why, until
it sleeps or is provisioned again, and nothing it started keeps running.
Sleeping a tenant stops its service and then its container, and ends its
wait for its disk. The container's desktop asks its programs to quit while
its display is still up, Brave too, in a scope of the agent's user
manager, and kills any still running 5 seconds later. Only once they are
gone does it ask the user manager's services, such as those the session's
bus starts, which a program may call as it quits, and it kills any still
running 2 seconds later. The host kills a container still stopping after
17 seconds. A request for a tenant that another request is
provisioning waits until that one ends, and then goes on as if it had come
then; with the same `H` and `wait: "claimed"`, it is answered at once.

A request for a tenant that runs already gets it as it is, once its `H`
opens the tenant's disk, and makes its owner the tenant's. It must ask for
the tenant's service, with the same config, and may not have
`expect_existing` if this wake formatted the disk; otherwise it is a 409
`Conflict`.

A tenant's id is new at every wake, so a tenant once slept is never
provisioned again: hostd remembers the last 1024 it slept and refuses
them, 410 `TenantSlept`, whether the request came after the sleep or
waited on the tenant's provisioning. Once hostd starts to shut down, it
claims no slot, 503 `ShuttingDown`.

`checks.x86_64-linux.tenant-boot` makes and opens a tenant's two volumes
with the options hostd uses, and starts its container three times, the
third in another slot, as hostd does: on the instance volume, then the
home brought in by a unit sandboxed as hostd is. It checks each time that
the computer is `desktop`, whatever the slot, that nothing needing the
home runs before it arrives, that the start leaves its slot's routes and
traffic shaping in place, its tool server and desktop listening, the
agent's files uid 1000 on disk and its agent able to sudo, and that the
stop needs no SIGKILL. The first time, it also checks that a notification
the agent sends shows on its desktop, and opens a page in Brave, opened
as a user opens it, so that Brave moves itself out of the desktop's unit;
and it stops the agent's xfconfd just before the stop, so that the
desktop's panel, which calls it as it quits, starts it again. The next
two times, it checks that Brave quit at the stop as a session ends, not
as it crashes; the second time, also that Brave, opened again, shows that
page again, though the lock Brave left in the home was first pointed at
another computer. The third time, it starts two programs of the agent's
that ignore SIGTERM, one in the desktop's unit and one a service of the
agent's user manager, and checks that the stop kills the first 5 seconds
in and the second 2 seconds after. It prints how long each step took,
the CPU the start used, the container's boot as its systemd saw it, and
what each stop waited for longest, or what it killed and what that was
doing. Its VM has no KVM and runs several times slower than a host, so
the times are for comparing with each other.

## Storage

A tenant has two LUKS2 volumes with ext4 inside, keyed from `H` (see
"Keys") and open only while it runs. Their keys reach
`cryptsetup` on its stdin and are never written anywhere.

| Volume | Backing | Key | Mounted at |
|---|---|---|---|
| data disk | an attached Azure managed disk, LUKS2-labelled with its `data_disk_id`; outlives hosts and instances | `derive_data_disk_key` | `/run/lexe-cloud/homes/<slot>`, brought into the running container as `/home/agent`, idmapped |
| instance volume | `/var/lib/lexe-cloud/instances/<instance_id>.img`, a sparse 8 GiB file; disposable | `derive_instance_key` | `/var/lib/nixos-containers/<slot>`, the container's root |

Provisioning opens the attached disk (`/dev/disk/azure/scsi1/lun<n>`)
labelled with the request's `data_disk_id`. A new disk has no label: it is
the disk attached under the name the control plane gives it,
`lexe-cloud-disk-<data_disk_id>`, at the LUN the instance metadata
service lists for that name, and provisioning formats it, if it is blank,
and labels it once it has a filesystem. hostd asks the instance metadata
service at most once every 2 seconds, sharing the answer among the
tenants waiting for their disks, well under its limit of 5 requests a
second. The service has listed a disk 35 to 59 seconds after its attach
completed, though the disk was in `/dev` before then. Until it is listed,
a new disk is `absent` to `/provision/key`. A failed answer says nothing: a
waiting tenant waits on, and `/provision/key` answers 503 `AtCapacity`, to
be retried. Any other blank disk may be another tenant's, so hostd never
takes one for being the only one. A
blank disk for a request with `expect_existing` fails the tenant, as do
two disks with its label or a disk under its name that is neither blank
nor labelled with its id.

Provisioning makes the instance volume, if the host has none for the
instance yet, while it waits for the data disk, as
`<instance_id>.<tenant_id>.new`, boots the container on it there, and puts
it in place only once the data disk has opened: a wrong `H`, which only
the data disk shows on an instance's first wake on a host, leaves none,
and nor does a start that fails or sleeps first, once it has stopped the
container. hostd deletes the instance volumes as it starts, so none is
opened after a crash, and one is made without what only a crash would
need: a journal, and inode tables zeroed, which the kernel would otherwise
do as the tenant boots. It has one key, so its LUKS2 keyslots area holds
one, in place of 16 MiB. A slot's container unit asserts that the
instance volume is mounted, and hostd checks that the data disk is before
it brings it in, so nothing a tenant writes reaches the host in the clear.
What it writes at `/home/agent` before its home arrives stays on the
instance volume, hidden once the home is there. A tenant's
`/nix/var/nix/{profiles,gcroots}` binds stay on the host's root, which is
a tmpfs on the image. To give a host a data disk:

```sh
az disk create -g lexe-cloud-staging-fleet -n lexe-cloud-disk-<data_disk_id> \
  --size-gb 8 --sku Premium_LRS
az vm disk attach -g lexe-cloud-staging-fleet --vm-name <vm> \
  --name lexe-cloud-disk-<data_disk_id>
```

## Tenants

The host's tenant slots are `lexe-cloud.tenantSlots` in
`nix/hosts/lexe-cloud-host.nix`. To add one, add `slot5.uidBase = 393216;`
(a fresh multiple of 65536; it also picks the slot's subnet, here
10.231.6.0/24) and deploy. A host with one slot is a dedicated host.

A tenant reaches the internet and nothing else: not the host, other
tenants, private or link-local ranges (the VNet, IMDS) or Azure's wire
server, no outbound mail (ports 25, 465 and 587), and DNS only through the
host's resolver at its gateway, `10.231.<n>.1` (DNS over HTTPS looks like
any other HTTPS, so it gets through). Its traffic is capped at the slot's
`bandwidth`, 20 Mbit/s each way by default, except its desktop's
streams to hostd, its screen and its sound. It opens at most the slot's
`connectionRate` new connections a second to the internet, 50 by default,
after a burst of 4 seconds' worth (200, enough for a page load): the host
drops the rest, which bounds how fast a tenant scans from our addresses.
Only new connections through the host count, not its desktop's streams to
hostd nor the packets of connections already open.
`nix/tests/egress-probes.sh` probes all of it on a host. The
`tenant-egress` check runs it on VMs, against a machine that stands in
for the internet and the cloud's metadata service and wire server, and
names the probes it skips; an operator runs it on a host in the cloud.

The `lexe-cloud` CLI (`client/`) provisions tenants without a browser.
Every host command first fetches `/attest` with a fresh nonce over TLS
that records the certificate the host presents, verifies the document as
`lexe-cloud-attest verify` does (same flags), and then talks to the host
only over TLS pinned to that certificate. `provision` reads `R` and sends
the host `H` and the owner it derives from it. Ids are 16 random bytes,
hex (`openssl rand -hex 16`).

```sh
lexe-cloud keygen -o r.hex    # R, hex; the file must not exist
lexe-cloud provision https://<host>:7443 --manifest releases.json \
  --root-secret-file r.hex --tenant-id <id> --instance-id <id> --data-disk-id <id> \
  [--expect-existing]    # once the data disk has been provisioned
  [--service <name> [--service-config <file.json>]]    # see "Tenant services"
  [--wait claimed]    # answer once it has its slot (see "Provisioning")
lexe-cloud status https://<host>:7443 --manifest releases.json \
  --control-token-file token
lexe-cloud sleep https://<host>:7443 --manifest releases.json \
  --tenant-id <id> --control-token-file token
lexe-cloud keys deposit https://<key host>:7443 --manifest releases.json \
  --root-secret-file r.hex --log-policy policy.json \
  --instance-id <id> --data-disk-id <id> [--service <name> ...]
lexe-cloud keys records https://<key host>:7443 --manifest releases.json \
  --root-secret-file r.hex [--cert-key <as deposit printed it>]
lexe-cloud keys withdraw ...    # as records
lexe-cloud keys handoffs https://<key host>:7443 --manifest releases.json
```

A host switched in place matches no published release, and its PCR 9 covers
the kernel command line, which names the system generation, so it changes
whenever a new generation boots. To test against it, make a debug manifest
from a document it serves, pass `--allow-debug`, and redo it after a deploy
and reboot:

```sh
curl -sk "https://localhost:7443/attest?nonce=$(openssl rand -hex 32)" | jq '{releases: {(.release): {
  image_id: ("0" * 64), revision: "test-host", release_date: "", release_url: "", debug: true,
  azure_cvm: (.evidence.tpm_quote.pcrs | {pcr4: ."4", pcr9: ."9", pcr11: ."11"})}}}' > test-host.json
```

On the host, `lexe-cloud-tenant` reaches into a slot:
`sudo lexe-cloud-tenant run slot1 --uid=agent -- id`,
`lexe-cloud-tenant ip slot1`.

Each tenant's Xvnc listens on port 5901, and its sound's encoder on port
5902, which only the host reaches; users open their desktop and its sound
through hostd (see "Desktop sessions"). To debug
one with a VNC viewer: `lexe-cloud/ops/desktop-tunnel.sh slot1` (set
`SSH_OPTS` for your keys), then `vncviewer localhost:5901`. Without the
script, tunnel by hand (a slot at uid base `n * 65536` lives at
`10.231.<n>.2`, so slot1 is `10.231.2.2`, slot3 `10.231.4.2`):

```sh
ssh -N -o ExitOnForwardFailure=yes -p 22022 -J azureuser@104.42.47.113 \
  -L 5901:10.231.4.2:5901 deploy@10.3.1.7
```
For the agent stack, put `TINFOIL_API_KEY=...` in the tenant's
`/home/agent/env/sensitive.sh`; the router starts when the file changes.

## Tenant services

A tenant service is a program in the measured image that hostd runs for
one tenant, on the host and outside the tenant's container: the place for
what the tenant's own root user must not reach. A host has the services
`lexe-cloud.tenantServices.<name>` declares (`nix/modules/host.nix`; the
image has one, `lexe-bot`, see "lexe.bot's home"), each with its `command` and its
`memory`, `cpu` and `tasks` limits, and `hostd.nix` names them to hostd
with `--service <name>`. A provision request may ask for one, as `service:
{ name, config }`: a name of 1 to 32 of `[a-z0-9-]`, and any JSON of at
most 16 KiB as its config. hostd refuses a service the host doesn't have,
400 `UnknownService`.

hostd starts the service as soon as it claims the tenant's slot, before
the tenant's data disk is even attached (see "Provisioning"), and stops it
before the container when the tenant sleeps or fails to start: SIGTERM,
then SIGKILL after 5 seconds. A service whose container stops later runs
on until the tenant sleeps. The service gets, on a real host as under
`--platform none`:

- `$CREDENTIALS_DIRECTORY/secret`: its secret, `H`'s for its name (see
  "Keys"), hex.
- `$CREDENTIALS_DIRECTORY/config`: its client's config.
- `LEXE_CLOUD_SLOT`, `LEXE_CLOUD_TENANT_ID` and `LEXE_CLOUD_TENANT_ADDR` in
  its environment: its tenant's slot, id and container address.

On a real host a service is the template unit
`lexe-cloud-service-<name>@.service`, whose instance is the slot. hostd
writes the service's files to `/run/lexe-cloud/services/<slot>/<name>/`, a
tmpfs that only root reads: `secret` and `config`, which the unit loads
with `LoadCredential=`, and `env`, which holds the tenant's id.

Each instance runs as a dynamic user and group of its own,
`lexe-<name>_<slot>` (at most 31 characters, which `host.nix` asserts for
every service and slot), in a PID namespace of its own, with
`ProtectSystem=strict`, `ProtectHome`, `PrivateTmp`, `PrivateDevices`,
`NoNewPrivileges` and the rest of systemd's sandboxing. So one tenant's
service neither sees nor signals another's, nor reads its environment or
credentials. As PID 1 of its namespace it gets from outside only the
signals it handles, and SIGKILL, so a service that doesn't handle SIGTERM
stops only at the SIGKILL.

It reaches the internet and its own tenant's container, which its slot's
drop-in allows, and nothing else: not the host, the VNet, link-local
addresses (IMDS, and all of `fe80::/10`), Azure's wire server or other
tenants (`IPAddressDeny=`, the tenants' egress policy's ranges). Of the
host's path sockets, it sees only nscd's, through which it resolves
names: `/run` and `/nix/var` are empty in its view, but for its
credentials, so no daemon on the host, D-Bus, systemd or the Nix daemon
among them, acts for it. A service's own module may bind in another, as
`lexe-bot`'s does systemd's notify socket (see "lexe.bot's home").
Abstract sockets are another matter: they belong to the network namespace,
not the file system, and the service shares the host's, as it reaches the
internet through the host's. So it may connect to any abstract socket a
host daemon listens on. On the image the only one is systemd-udevd's, on
which udevd hears from its own workers and ignores any other sender. A
network namespace of the service's own, with a veth and the tenants'
egress policy as each container has, would end it.

The unit is bound to hostd's (`BindsTo=`), so nothing of a tenant
outlives hostd. `checks.x86_64-linux.tenant-service` checks the units of
a host with a sample service, and runs two slots' instances of it at once
on a VM (`nix/tests/tenant-service.nix`).

Under `--platform none`, `--service <name>=<command>` makes hostd run the
command itself, with `sh -c`, in a process group of its own; the files are
in a temporary directory, and the tenant's address is the fake desktop's.

## lexe.bot's home

lexe.bot's agent, `lexebot` (`../lexe-bot/README.md`, "lexebot"), runs a cloud
home in two parts on two sides of the container, one binary, built from
`../lexe-bot` (`nix/modules/lexebot.nix`):

- On the host, the tenant service `lexe-bot` is `lexebot run`. A client that
  provisions its tenant with that service, and the home's config, starts
  the home, which holds the agent secret, the service's secret for its name
  (see "Keys"). Outside the container, neither the agent's tools nor the
  tenant's root reach it.
- In each tenant's container, `lexebot computer --listen 0.0.0.0:3300` runs as
  `agent`, the desktop's user, from boot, in `/home/agent`, restarted when
  it dies. It is the home's computer: the agent's commands and file tools
  act there, as the person at the desktop could.

The tool server has no authentication, so the network guards it. Its
tenant's service reaches it (its slot's drop-in allows the container's
address), and nothing else of the host's tenants does: not another
tenant's service (`IPAddressDeny=` on the tenants' range), not another
tenant's container (the host drops traffic between tenants' veths), not
the internet (the host forwards nothing to a container but replies). The
host's own daemons, root's, still can.

The home's model calls leave through `tinfoil-proxy` on the host, the
provider proxy, at `http://127.0.0.1:7445/v1`, which the image gives
`lexebot` as `LEXE_BOT_PROVIDER_URL` (`nix/modules/lexebot.nix`). It
verifies the provider's enclave and seals each request to it. A proxy in the
container would be the agent's to rewrite. It runs as a dynamic user,
sandboxed as tenant services are, reaches the internet and none of the
host's neighbours, and keeps no key: `lexebot` sends the home's with each
request. Nor does it pick a request's prompt-cache namespace: a request's
own `user_cache_secret`, which each of `lexebot`'s carries, passes through
untouched (tinfoil-proxy's `user_cache_secret.go`, whose tests run in its
package's build); one without gets the proxy's, a random one it keeps in
memory, having no home to persist it in. The proxy verifies the enclave
before it listens, seconds after it starts, and counts as started once it
listens, or after 30 s. The `lexe-bot` service's instances start after it,
so a home's first turn after boot finds it, and none waits longer on a slow
proxy.

The home's web searches leave through a second `tinfoil-proxy`, the search
proxy, at `http://127.0.0.1:7446/mcp`, which the image gives `lexebot` as
`LEXE_BOT_SEARCH_URL`. It is pinned to Tinfoil's web search enclave
(`--host websearch.tinfoil.sh --repo tinfoilsh/confidential-websearch`), the
only one it verifies, even when it reconnects, so a query passes only
through something attested. It is sandboxed and reaches what the provider
proxy does, and keeps no key either. No home waits for it, so a slow search
enclave never holds up a home's start: a search made before it listens says
it isn't ready yet.

What listens on a host (`ss -ltn`), and what reaches it:

- hostd's API, `0.0.0.0:7443`: the internet, and so a `lexe-bot`
  instance at `127.0.0.1`, which gains nothing by it: hostd never reads a
  peer's address, and answers only what it authenticates.
- The provider proxy, `127.0.0.1:7445`: the `lexe-bot` service's instances.
- The search proxy, `127.0.0.1:7446`: the `lexe-bot` service's instances.
- resolved's stubs: the host's, at `127.0.0.53` and `127.0.0.54`, and each
  tenant's, at its slot's gateway, port 53. No tenant service reaches
  them, and a container only its own gateway's (see "Tenants").

Tenant services' filters name addresses, not ports. The `lexe-bot`
service's instances reach `127.0.0.1`, so every listener on it or on every
address; no other tenant service reaches a loopback address. LLMNR, which
would listen on every address, is off. The debug image adds sshd, on port
22022 of every address, which takes only operators' keys.

Of the host's path sockets, the `lexe-bot` service's instances see nscd's
and systemd's notify socket. A home that keeps failing is restarted ever
later, up to 5 minutes apart, and `lexebot run`, once it has run a while,
resets the delay with `RESTART_RESET=1` on that socket; systemd takes a
message there only from the unit's main process, and only about that unit.

`checks.x86_64-linux.lexebot` checks the image's units as built, and runs
`nix/tests/lexebot-network.nix`: on a VM of the image's modules, with
listeners in place of hostd and the proxies and network namespaces behind
`ve-<slot>` veths in place of containers, what listens on the host is the
list above; a `lexe-bot` instance reaches its own tenant's port 3300, both
proxies and hostd's port, and not another tenant's nor a DNS stub; another
tenant service reaches its tenant but neither proxy nor hostd's port; and
neither another tenant's namespace, nor one beyond a link that isn't a
tenant's, reaches a tenant's port 3300, nor does a tenant reach the host's.
The provider proxy's listener starts 3 s late, as the real one does, and a
`lexe-bot` instance started with it reaches it on its first try. A
stand-in for `lexebot run` resets its restart counter from inside its
unit, which sees of `/run` only its credentials and those two sockets.

Every tenant still has the lexe.bot profile, `nix/modules/lexe-bot.nix`, its
own proxies and Claude Code inside the container, which `flake.nix` imports
into each tenant; `lexebot` uses none of it.

A browser in the desktop reaches the profile's ports, tinfoil-proxy's 3301,
maple-proxy's 3302 and claude-code-router's 3456, and a web page must get
nothing done there. So each refuses, before anything else, a request with
`Sec-Fetch-Site`, which a current browser adds to every request a page
makes to a loopback address; with `Origin`, which a browser adds to a
page's requests but its plain GETs and HEADs; or whose `Host` is not its own
port on loopback, as when a page reaches it under a name of its own (DNS
rebinding). It answers 403 with a fixed text, and logs nothing of the
request. The proxies do so by a patch, `refuse-web-pages.patch` beside each
package (maple-proxy's also stops it reading a `.env`), the router by a
preload, `nix/modules/claude-code-router-guard.js`, which the image's `ccr`
loads, so `ccr ui`'s page doesn't load in the desktop. What runs as `agent`
sends none of these and is served: Claude Code, and a `ccr` the person
starts by hand, whose server is guarded all the same. The host's two
proxies are the same patched `tinfoil-proxy`, and `lexebot`'s requests to
them carry neither header and the loopback's `Host`.
`checks.x86_64-linux.lexe-bot-ports` runs the profile on a VM with no
network and made-up keys: on each port, what a page could send gets the
403, and what Claude Code, the router or `curl` sends gets the program's
own answer; and the `ccr` on the agent's PATH sets the preload.

## Desktop sessions

A browser cannot pin hostd's self-signed certificate, so it reaches a
desktop through the control plane's relay, and the session is encrypted
end to end at the application layer instead (`core/src/session.rs`). The
relay is untrusted and sees only ciphertext:

1. The browser verifies the host's attestation document in `lexe-cloud-wasm`:
   `verify(doc_json, nonce_hex, cert_der, policy_json, collateral_json)`
   checks the document as `lexe-cloud-attest verify` does, with the DER
   certificate hostd presented to the relay (its SHA-256 must be the
   document's `tls_cert`), and returns what it proved and the certificate's
   public key. The `fake` policy accepts `--platform none`'s evidence after
   checking only the nonce and certificate; production builds of the web
   client refuse it.
2. `POST /session` with `{ tenant_id, client_pk, nonce, user_sig }`: an
   ephemeral P-256 key (SEC1, uncompressed) and the attestation nonce,
   signed (ed25519) by the user key over `"lexe.cloud/session/v1" || nonce
   || tenant_id || client_pk`. hostd answers only the tenant's owner, as
   its provision request named it (403 otherwise, and for a tenant it
   doesn't have), with `{ session_id, host_pk, sig }`: its own ephemeral
   key, and an ECDSA P-256/SHA-256 signature (`r || s`) by the certificate's
   key over the transcript `"lexe.cloud session v1" || nonce || tenant_id ||
   client_pk || host_pk`. Both ends derive the AES-256-GCM key as HKDF-SHA256
   of the ECDH secret, with salt `LEXE-REALM::Session` zero-padded to 32
   bytes and the transcript as info.
3. `GET /tenants/<tenant_id>/desktop?session=<id>` upgrades to a WebSocket
   carrying the tenant's VNC server (Xvnc on port 5901 at the slot's
   address, which only the host reaches). A session opens once, within a
   minute, for its tenant. Every binary message is AES-256-GCM under the
   key, with the nonce `direction || counter`: one byte, 0 from the client
   and 1 from hostd, then the message's index in its direction as 11 bytes
   big-endian. A message that fails to open closes the socket (1008).
   hostd closes the socket, and the VNC connection behind it, once the
   client has sent nothing, not even a ping, for a minute; the relay pings
   every 30 seconds.
4. `GET /tenants/<tenant_id>/audio?session=<id>` upgrades to a WebSocket
   carrying the tenant's sound, under a session of its own, agreed as in
   step 2: a second stream under one key would reuse its nonces. hostd
   connects to the tenant's encoder (port 5902 at the slot's address), and
   refuses one that doesn't answer before the upgrade, 502 `NoDesktop`, as
   a desktop that isn't running is refused. The encoder sends what plays in
   the desktop as Opus at 48 kHz, stereo, in 20 ms frames, each packet in
   RTP behind its 16-bit length (RFC 4571); hostd seals what it reads, at
   most 64 KiB to a message, and parses none of it. Nothing goes the other
   way, and the desktop has no microphone: a binary message from the client
   closes the socket (1008), and pings keep it open as the desktop's.

The relay sees no content, but it sees the size and timing of every
message. The screen's tell when the desktop changes. The sound's tell when
it plays, and a little of what plays: through silence the encoder sends a
3-byte packet every 400 ms (Opus's DTX) in place of one every 20 ms, and
the size of each packet varies with what it carries.

The clipboard travels inside the session with the rest of the VNC stream,
as text: Xvnc handles it itself. The web client puts what the desktop
copies on the browser's clipboard, but sends the browser's clipboard to the
desktop only when the user pastes into it, never on focus or a timer:
every program in the desktop can read its clipboard, so text copied for
something else must not arrive there unasked.

Build the module for the browser with `just wasm-build <dir>` (here) or
`just lexe-cloud frontend-wasm`, which puts it where the web client loads
it. ring's C needs a clang that targets wasm32 and an archiver that
indexes wasm objects; the recipe takes both, and the `wasm-bindgen` CLI that
matches the crate, from the flake's nixpkgs.

## Provisioning from the browser

The browser can't pin hostd's certificate either, so it can't send `H`
over attested TLS as the CLI does. It seals its provision request to a
single-use key that the attested certificate's key signed, and the relay
forwards ciphertext (`core/src/provision.rs`). HPKE is `lexe_crypto::hpke`: RFC 9180
single-shot base mode, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256,
ChaCha20-Poly1305.

1. The browser verifies the host for a fresh nonce, as for a session.
2. `POST /provision/key` with `{ tenant_id, instance_id, data_disk_id,
   nonce }`. hostd refuses the ids as provisioning would (no free slot,
   another tenant's instance or disk), then makes a fresh X25519 key pair,
   keeps it for the tenant for at most a minute, in place of any it had (at
   most 16 tenants' at once), and answers `{ provision_pk, data_disk, sig
   }`: `data_disk` is `blank` if provisioning would format the blank disk
   attached for it, or this wake did, else `existing` if an attached disk
   is labelled with the id or the tenant runs already, and `absent` if
   neither is attached yet and provisioning would wait for one (see
   "Storage"); `sig` is ECDSA
   P-256/SHA-256 (`r || s`) by the certificate's key over the transcript
   `"lexe.cloud provision v1" || nonce || tenant_id || instance_id ||
   data_disk_id || provision_pk || d`, where `d` is one byte, 0 for
   `existing`, 1 for `blank` and 2 for `absent`.
3. The browser checks `sig` against the key of the certificate it
   verified and seals the `ProvisionRequest` JSON for the same ids, with
   `expect_existing` set if `data_disk` is `existing` (for `absent`, the
   client knows whether it provisioned the disk before), to
   `provision_pk`, with the transcript as HPKE `info` and an empty `aad`.
   In the browser
   this is `lexe-cloud-wasm`'s `seal_provision(request_json,
   response_json, tls_spki_hex, root_secret, expect_existing)`, core's
   client half, which derives `H` and the owner from `R`; the page never
   passes `expect_existing`, so that a blank disk is formatted.
4. `POST /provision/sealed` with `{ tenant_id, sealed }`, `sealed` being
   HPKE's `enc || ct`, hex. hostd takes the tenant's key, which then opens
   nothing else whether or not this succeeds (404 `NoProvisionKey` if it
   has none, or it expired), opens the request (400 if it doesn't open or
   names other ids than the key's) and provisions it as `POST /provision`
   does.

The relay can refuse service, but it can't learn `H`, nor get it sealed
to any key but the attested host's, for other ids, or for a disk state
the host didn't sign; and a sealed request opens once, within a minute,
on the host that issued its key.

## The key service

A desktop wakes once its user's client provisions it, so a desktop can't
otherwise wake with nobody present, as a sponsor's scheduled work needs it
to (lexe.bot's routines). The key service is how it can: hostd keeps users'
host secrets in memory, each left there by its user's client (a
*deposit*), and gives one to another host only once it has verified that
host as a client would (`core/src/key_service.rs`,
`hostd/src/key_service.rs`). Every host whose image names a release log for
it runs it; the control plane sends every deposit to one, its key host.
The control plane carries every message and is trusted with none: a
deposit is sealed to the key host, a release to the host it is for, and
both answer signed.

A host is a key host or a tenant host, never both, whatever the control
plane asks (`hostd/src/role.rs`), so that an escape from a tenant's
container never reaches a deposit. The first request that only one kind
takes decides, until hostd restarts: a deposit key, a forget, or the first
step of a handoff on either side, makes a key host, which then refuses
`/provision/key`, `/provision` and `/provision/sealed`, 409 `KeyHost`; a
provision key or a provision makes a tenant host, whose key service then
refuses `/keys/deposit/key`, `/keys/deposit`, `/keys/release/begin`,
`/keys/release`, `/keys/forget` and a handoff's routes, 409 `TenantHost`,
though it answers `/keys/records` and `/keys/handoffs`. A restart of hostd forgets
the deposits with everything else it held, so a former key host may then
take tenants, and an escape from one finds nothing. A former tenant host
may then become a key host too, but an escaped tenant may have kept root
on the VM through hostd's restart, so the fleet boots every key host new.

The log the key service trusts hosts by is in the image:
`lexe-cloud.keyService.logPolicy`, a client's `policy.json`
(`nix/modules/hostd.nix`, which writes it to
`/etc/lexe-cloud/key-service.json` for `--key-service`). So the control
plane can't change it, and an image trusts one log. The flake builds one
image per environment, each from its `nix/hosts/<env>-log-policy.json`
(staging's log is `staging.lexe.cloud/releases`, prod's
`app.lexe.cloud/releases`): a release is one version, built and logged
once in each. Prod's outputs exist once its file does, and
`checks.key-service` checks every file there. The policy's floor is
ignored: the key service keeps its own, which starts at its host's release
and rises with every release proof it accepts, so it never releases to a
host on an older release, or proven at a smaller checkpoint, than one it
accepted. Under `--platform none`, `{"kind": "fake"}` trusts fake
evidence, as the web client's dev builds do; a real platform refuses it at
start.

A deposit:

1. The client verifies the key host's attestation document for a fresh
   nonce, as for any host.
2. `POST /keys/deposit/key` with `{ owner, nonce }`: a fresh X25519 key for
   that owner, which hostd keeps for a minute in place of any it had (16
   owners' at most, 503 `AtCapacity` past that), and the policy it releases
   by, signed by the certificate's key over the deposit transcript (see
   "Signatures"). The client checks the signature, and that the policy is
   the one it trusts hosts by, its floor aside, which the client must hold
   itself, as the CLI's `--log-policy` and the web client's built-in log
   are; a withdrawal may go to any key host.
3. `POST /keys/deposit` with `{ owner, sealed }`: sealed as for
   provisioning (HPKE, with the transcript as `info`), the owner's signature
   and then the JSON of the deposit, `{ instance_id, data_disk_id,
   host_secret, service }`, or `null` to withdraw. The key opens one
   request, whether or not it succeeds (404 `NoDepositKey` after), and the
   owner must have signed it (403 `NotOwner`). hostd holds the deposit in
   place of the owner's last one, or drops it, and answers `{ state, sig }`:
   the JSON of what it now holds for the owner, `{ instance_id,
   data_disk_id, service, deposited_at, expires_at }` or `null`, never the
   secret, signed over the transcript. The client checks that it holds what
   was sent. A deposit expires after `lexe-cloud.keyService.depositDays`
   (default 30): hostd then drops it, unreleased, and its client leaves it
   again before that. With `lexe-cloud.keyService.maxDeposits` owners
   (default 4,096), with a deposit or only records of one, a new owner's
   deposit takes the place of the owner with only records whose latest is
   oldest, or is refused, 503 `DepositsFull`, if every owner holds a
   deposit, none of which is dropped for it.

A release, which the control plane asks for:

1. `POST /keys/release/begin` with `{ owner }`: a nonce for one release of
   the owner's deposit, kept for a minute (16 at most). 404 `NoDeposit`, 429
   `ReleaseLimit`.
2. The control plane fetches the target host's document for that nonce,
   and asks it for a provision key for the deposit's desktop, a new tenant
   id and the nonce (`POST /provision/key`).
3. `POST /keys/release` with `{ owner, nonce, tenant_id, target: { doc,
   tls_cert, collateral, proof, revocations }, provision_key }`, answered
   with a `SealedProvisionRequest`, which the control plane gives the
   target's `POST /provision/sealed`. hostd checks, in this order:
   1. The nonce was issued for this owner within the minute and not used;
      this request uses it, whatever follows (404 `NoReleaseNonce`). The
      owner holds a deposit (404 `NoDeposit`) and is within its limit (429
      `ReleaseLimit`).
   2. The target, as a client verifies a host, by the policy and the floor
      (403 `TargetUntrusted`): its certificate parses, and its document
      names its VM by its AK certificate (a TDX document, which has none, is
      refused); the document answers the nonce and binds the certificate;
      the release proof is signed by the policy's keys, at a checkpoint no
      smaller than the floor, for a release no older, not debug and not
      revoked by any of `revocations`; then the evidence, with Intel's
      collateral at hostd's own clock, whose measurements are that
      release's.
   3. Under one lock with what follows: the owner still holds a deposit,
      the owner and the target's VM are within their limits, and the
      target's release is no older than the floor as it now is, which
      another release may have raised since step 2.
   4. The provision key is for an existing data disk or one not attached yet,
      never a blank one (409 `Conflict`), and the attested certificate's key
      signed it for `tenant_id`, the deposit's instance and data disk, and
      the nonce (403 `TargetUntrusted`).
   5. hostd seals the deposit's provision request to it, with
      `expect_existing`, the deposit's tenant service and `wait: claimed`,
      counts and records the release, and raises its floor, which only
      ever rises.

`POST /keys/records` with `{ owner, nonce, user_sig }`, signed by the owner
(403 `NotOwner`), answers `{ records, sig }`: the JSON of the owner's
deposit, as above, and its last 64 releases, each `{ at, release, host,
tenant_id }` (`host` is the SHA-256 of the VM's AK certificate), signed
over the nonce, the owner and that JSON.

`POST /keys/forget` with `{ instance_ids }` and the control plane's token:
once the control plane has deleted these desktops, hostd drops any deposit
for each, as a withdrawal does, so that a deleted account's host secret
doesn't outlive it until the deposit expires. The owner keeps its records.
It answers `{}` whether or not it held one; like a client's request, it is
refused 409 `HandedOff` by a key host that handed off and 503 `TakingOver`
by one taking over, so the control plane sends it again, to the host that
then holds the deposits.

A handoff moves everything a key host holds to a new one, so that the
fleet can replace its key host, as every release does, and keep the
deposits. The old host verifies the new as it verifies a release's
target, the new verifies the old, and the old then holds nothing: a move,
never a copy. The control plane asks for it and carries it, and every
request of the five below takes its control token.

1. `POST /keys/takeover/begin` on the new host: a nonce to fetch the old
   host's document with, kept for a minute in place of any it had. The new
   host must hold nothing, here and at steps 3 and 5: no deposit, no
   record and no link (409 `NotEmpty`). From here until it has taken
   over, or the nonce or key it keeps expires, it serves no client: a
   deposit key, a deposit, records, a release and its links are 503
   `TakingOver`.
2. `POST /keys/handoff/begin` on the old host: a nonce to fetch the new
   host's document with, kept likewise.
3. `POST /keys/takeover/key` on the new host, with `{ nonce, handoff_nonce,
   source: { doc, tls_cert, collateral, proof, revocations } }`: its own
   nonce, which this request uses, whatever follows (404 `NoHandoff`), the
   old host's nonce, and the old host's document for its own. It verifies
   the old host as it would a release's target (403 `TargetUntrusted`),
   but for the floor: a roll moves from an older release, so any release
   in the log passes that is not debug and not revoked by `revocations`.
   It answers `{ takeover_pk, sig }`: a fresh X25519 key, which it keeps
   for a minute with the old host's certificate key, signed by its own
   over the handoff transcript (see "Signatures"), which names both
   nonces, the key and the policy the new host releases by.
4. `POST /keys/handoff` on the old host, with `{ nonce, takeover_nonce,
   target: { doc, tls_cert, collateral, proof, revocations }, key: {
   takeover_pk, sig } }`. It checks, in this order:
   1. The nonce is the one it issued, within the minute; this request uses
      it, whatever follows (404 `NoHandoff`).
   2. The new host, as a release's target (step 3.2 above): by the policy
      and the floor, so on no older a release than its own, or than any it
      has accepted (403 `TargetUntrusted`).
   3. The attested certificate's key signed `takeover_pk` for both nonces
      and for the old host's own policy (403 `TargetUntrusted`), so that a
      deposit never comes under a policy its client did not check.
   4. Under one lock, with the new host's release no older than the floor
      as it now is, which then rises to it, as at a release, it seals what
      it holds to `takeover_pk`, signs a *link* to the new host, and drops
      every deposit. From then on it holds nothing and takes nothing: a
      deposit key, a deposit, records, a release and each of these five
      routes are 409 `HandedOff`.

   It answers `{ sealed, link }`.
5. `POST /keys/takeover` on the new host, with `{ sealed, link }`. Its key
   opens `sealed` until it has taken one, or its minute ends (404
   `NoHandoff`). The certificate key it verified at step 3 must have
   signed the state inside and the link, and the link must name the new
   host's own certificate key (403 `TargetUntrusted`). It then holds what
   the old host held, and answers `{ deposits }`, how many.

`sealed` is HPKE's `enc || ct`, base64, sealed as a deposit is, with the
handoff transcript as `info`: the old host's signature, then the JSON of
`{ floor, links, owners, hosts }`. Each of `owners` is `{ owner, deposit,
records, released }`: the deposit as its client sent it, with its
`deposited_at` and `expires_at`, or `null`; the owner's records; and how
many seconds ago each release within the owner's limit was sealed. Each
of `hosts` is `{ host, released }`, the same for a VM's limit. The new
host keeps each deposit until the `expires_at` it came with, so a handoff
never renews one, and takes them all, whatever its `maxDeposits`. A
release that lowers `maxDeposits` below what the key host holds loses the
deposits at that roll, as the new host refuses the state. The new host
counts each release against its limits from when it was sealed, raises
its floor to the old host's, part by part, and keeps `links` with the new
link last, the latest 64. Deposit keys and release nonces that wait on
the old host are not moved.

A link is `{ from, to: { cert_key, vm }, at, sig }`: the old host's
certificate key, the new host's and its VM, and when, signed by the old
host's certificate key. It says that the holder of `from` moved all it
held to `to`, and holds nothing. `GET /keys/handoffs`, which any host with
a key service answers, is `{ links }`: those it took over, oldest first,
then its own once it has handed off.

Every check comes before step 4.4, which can't be undone. After it the
deposits exist only as sealed to the new host's key, which lives a minute,
in memory: if step 5 fails for that long, they are lost, as when a key
host is deleted, and each client deposits again when its user next opens
it. A handoff is one message, of at most about 28 kB an owner (a service
config of the largest size and 64 records), so 150 MB for 4,096 owners,
and a few kB an owner in ordinary use.

A client pins the key host that holds its deposit: its certificate key,
new at every start of its hostd, so that it names the very process that
holds the deposit, and its VM. A signed state or record counts for that
deposit only from that key, and a withdrawal is done only once that key
has signed the empty state. When the control plane offers another key
host, the client follows that host's links from its pin: the link from the
pinned key, which that key must have signed, then the link from the key
that one names, and so on (`core/src/key_service.rs`'s `follow`). If they
end at the host the client has just verified, its certificate key and VM
as the last link names them, its deposit moved there and its pin moves
too, leaving no copy behind: the pinned host signed that it holds
nothing. If they don't, as after a replacement with no handoff, or a lie,
the client's copy on the pinned host is an earlier copy, which lasts
until it expires (unless the new key host is a later hostd on the same VM,
whose start dropped it), and it deposits on the new one only if its user
wants unattended wakes. `lexe-cloud keys deposit` prints the key host's
identity, which `keys withdraw` and `keys records` take: they refuse a
host the pin doesn't lead to, and print the identity to pin next when it
moved. The web client shows each earlier copy until it expires (see
`lexe-cloud/README.md`, "Unattended wakes").
Both name a key host by its certificate key as the uncompressed P-256
point in hex, `04…`, which a person can compare by eye: the CLI in full,
the web client by its start. `--cert-key` also takes the key's SPKI.
Pins live with the client that made them, and no registry of copies is
kept. So a client with no pin, as a fresh browser, has no record of a
deposit: it says that one made from another browser or app may last until
it expires, up to the deposit's days after it was made, and can only be
withdrawn from where it was made, and never that unattended wakes are
off. A sponsor's client should keep its pin where all of a user's devices
see it, as lexe.bot's does in its own signed log.

A release counts against two limits for an hour: 6 of an owner's deposit,
and 16 to a host's VM, by its AK certificate, which survives its reboots
and hostd's restarts, but not a new VM. The limits are each key host's,
so copies of a deposit on several key hosts multiply them; the pin and
the expiry are what bound the copies. Deposits, records, the limits'
counts, the floor and the keys and nonces issued are in hostd's memory
only, and go when it stops; as the deposits go with them, a reset count
releases nothing. A handoff moves the deposits with their records, counts
and floor, so it resets no limit and leaves no copy. A host secret is
zeroized when its deposit is replaced, withdrawn, forgotten, handed off,
expires or is dropped. So are the buffers it is serialized into,
sealed from and opened into, in hostd and in the clients' halves alike: a
secret serializes as hex through a buffer of its own, not a `String`, and
the JSON around it is written once into a buffer sized for it, so that no
smaller buffer holding part of it is freed as it grows. Not zeroized: the
copies the stack holds for a moment as the secret moves, a tenant
service's config, which may hold secrets, as when hostd provisions a
tenant, and whatever a browser's JavaScript keeps.

What the control plane can't do: read a deposit or learn `H`; replay,
alter or swap a deposit or withdrawal; change the policy; release `H`
except to a fresh, attested hostd, for the user's own desktop and data
disk; have a disk formatted; put a tenant on a key host, or deposits on a
host that has run one; forge a record or a link; or move the deposits
except whole and once, to one attested key host that holds nothing, on no
older a release and under the same policy, unread and uncopied on the
way. What it can: refuse service; use up an owner's hourly limit; drop a
desktop's deposit, as it does once it deletes the desktop; erase
every deposit and record by deleting the key host, or by dropping a
handoff it asked for, which every user's switch then shows; choose which
attested host is the key host, which is the next, and which host gets a
release.

The choice of key host buys it nothing that a tenant's escape could use:
hostd refuses a tenant on a key host, and a deposit on a host that has run
one, so no escape from a container, the control plane's own tenant's or a
user's, reaches a deposit. What reaches every deposit on a key host is a
flaw in the released image itself that hostd's own API exposes, as the
control plane reaches it.

The choice of the next key host is that choice again, made for every
deposit at once and with nobody present: a handoff needs no client, where
a new key host otherwise gets a deposit only as each user's client leaves
one. It sharpens the one gap the role leaves. A host whose tenant escaped
and kept root through hostd's restart passes as a new key host, and a
handoff to it would give up every deposit together, with one link to show
for it, where releases to that host are limited and recorded one by one.
As the old host of a handoff it gets no secret, but the new host would
take its word for records, counts and a floor. The fleet boots every key
host new; hostd can't tell that it did.

The choice of target buys it more. A tenant host where a tenant escaped its
container is broken, and gets the key of each user released to it: one per
release, at most 16 an hour per VM, each in that user's record, which the
key host signs and the user's client keeps once read. The control plane can
create VMs, so the per-VM limit bounds each broken VM, not the fleet; the
per-owner limit, 6 an hour, and a deposit's expiry bound each user. Copies
of a deposit on several key hosts multiply the limits; the pin and the
expiry bound the copies.

It can hold back a revocation, or a newer checkpoint, since it brings the
proofs, as it does for browsers. The floor already refuses every release
older than the key host's own, or than any it has accepted, revoked or not.
What a withheld revocation leaves open is a release at or above the floor:
the key host's own, until the fleet rolls it, and a newer one that was cut
and then revoked. The runbook's revocation deletes the image from the
gallery, which the control plane's role can't publish to, and replaces the
key host, for that reason.

### Signatures

Two kinds of key sign: the user key (ed25519), and hostd's certificate key
(ECDSA P-256/SHA-256, new at every start). Each message starts with a
domain, none a prefix of another, then fields of fixed length, then at
most one JSON, exactly as sent, last. So no signature stands in for
another, of the same key or the other.

| Key | Domain | Then | Signs |
|---|---|---|---|
| user | `lexe.cloud/signup/v1`, `lexe.cloud/auth/v1`, `lexe.cloud/sponsor_grant/v1`, `lexe.cloud/sponsor_succession/v1` | the payload's JSON | the control plane's signed requests |
| user | `lexe.cloud/session/v1` | nonce, tenant id, the client's session key | a desktop session |
| user | `lexe.cloud/deposit/v1` | the deposit transcript, then the deposit's JSON | a deposit or withdrawal, inside its sealed plaintext |
| user | `lexe.cloud/records/v1` | nonce, owner | a records request |
| certificate | `lexe.cloud session v1` | nonce, tenant id, both session keys | a session |
| certificate | `lexe.cloud provision v1` | nonce, tenant, instance and data disk ids, provision key, disk state (1 byte) | a provision key; also the provision's HPKE `info` |
| certificate | `lexe.cloud deposit v1` | nonce, owner, deposit key, policy digest: the deposit transcript | a deposit key; also the deposit's HPKE `info` |
| certificate | `lexe.cloud deposit state v1` | the deposit transcript, then the state's JSON | the answer to a deposit |
| certificate | `lexe.cloud records v1` | nonce, owner, then the records' JSON | records |
| certificate | `lexe.cloud handoff v1` | the old host's nonce, the new host's, takeover key, policy digest: the handoff transcript | a takeover key; also the handoff's HPKE `info` |
| certificate | `lexe.cloud handoff state v1` | the handoff transcript, then the state's JSON | what a handoff moves, inside its sealed plaintext |
| certificate | `lexe.cloud handoff link v1` | the old host's certificate key, the new host's, its VM, the time (8 bytes, big-endian) | a link |

The policy digest is the SHA-256 of `lexe.cloud target policy v1`, a byte
for the policy's kind, and, for a log, its every field but the floor, each
of fixed length or prefixed with its length. The attestation's qualifying
data is SHA-256 of `lexe.cloud attestation v1`, the nonce and the
certificate hash, signed by the TPM.

## Verify a host

`lexe-cloud-attest` checks a host's attestation document against the newest
two releases in a release manifest: the TD quote against Intel's root, the
vTPM AK certificate against Microsoft's (the proof of cloud), and the
AK-signed TPM quote over the nonce and PCRs 4, 9, 11.

```sh
cargo run -p lexe-cloud-attest -- inspect doc.json
cargo run -p lexe-cloud-attest -- verify doc.json --nonce <hex> \
  --tls-cert <sha256 hex> --manifest releases.json [--allow-debug]
```

Instead of `--manifest`, `--release-proof proof.json --log-policy
policy.json [--revocations revocations.json]` trusts the release the host
proves is in the release log (see "Releases").
`verify` fetches the TD quote's collateral from Intel PCS unless given
`--collateral` (written by `fetch-collateral`), and exits 0 for a trusted
host, or 1 naming the failed check.

## Releases

A client trusts a release because it is in Lexe's release log, which
independent witnesses cosign, so Lexe cannot show one user a release the
rest of the world does not see (`lexe-cloud/doc/BUILD.md` section 6). The
formats are C2SP's, defined in `core/src/log.rs`; `attest/src/log.rs`
verifies them and `lexe-cloud-log` publishes them.

- The log is a directory of static files ([tlog-tiles]) that any CDN
  serves: `checkpoint`, a [checkpoint] signed by the log key and cosigned by
  witnesses ([tlog-cosignature], Ed25519); `tile/<L>/<N>`, the RFC 6962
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

```sh
lexe-cloud-log keygen log.key    # prints the public key; likewise release.key
lexe-cloud-log init site --log-key log.key --origin app.lexe.cloud/releases
lexe-cloud-log check site --policy policy.json
lexe-cloud-log append site result --log-key log.key --release-key release.key
lexe-cloud-log cosign-with site <witness URL>...    # c2sp.org/tlog-witness
lexe-cloud-log bundle site 0.1.0 > proof.json
lexe-cloud-log revoke site <image_id> --reason <why> --log-key log.key \
  --release-key release.key
lexe-cloud-log revocations site > revocations.json
```

`result` is the flake's `manifest`, built with `lexe-cloud.release.version`
set to a version the log has not seen. `check` checks that a log is the
one a client's `policy.json` trusts: its name, its checkpoint's signature
by the policy's log key, and its tiles; `append` and `revoke` check the
same, and that their keys are the policy's, given `--policy`. `keygen -`
writes the secret key to stdout, for a pipe into `age`, refusing a
terminal, and the public key to stderr. The client's `policy.json`:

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

`lexe-cloud-log witness --listen 127.0.0.1:0 --key witness.key --name
witness.example/w1 --origin app.lexe.cloud/releases --log-public-key
<hex>` is a fake witness for tests: it cosigns any checkpoint consistent
with the last one it cosigned, and keeps that state in memory.

[tlog-tiles]: https://c2sp.org/tlog-tiles
[checkpoint]: https://c2sp.org/tlog-checkpoint
[tlog-cosignature]: https://c2sp.org/tlog-cosignature
[signed note]: https://c2sp.org/signed-note

## Notes

Findings from bringing this up on a host switched in place (Standard_DC2es_v6,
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
  run their own resolved against the host's, at their gateway.
- Under networkd, systemd's `80-container-ve.network` also configured the
  tenants' veths: a DHCP server, router advertisements, and link-local and
  `192.168.x.x/28` addresses, from the first of which the host connected
  to tenants. `host.nix` leaves `ve-*` unmanaged.
- nftables matches interfaces with `ve-*`; iptables' `ve-+` matches
  nothing. The policy is stricter than the prototype's, which let tenants
  reach the host's own sshd (through their gateway address) and every
  other VM in the VNet. Now only the internet is reachable (see
  "Tenants").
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
- Containers without `autoStart` are never restarted by a switch, so a
  slot's config changes apply to the next tenant hostd starts in it. A
  switch that restarts hostd sleeps every tenant.
- Chromium's own sandbox works in a tenant, as tried with Chrome:
  renderers run in a nested user namespace and their own PID namespaces
  with seccomp.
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
  hostd provisions a tenant on a blank 8 GB Premium SSD (format, mkfs, a
  new instance volume, first container boot) in 4.9 s, and on an existing
  data disk and instance volume in 3.3 s; a wrong `R` fails in 70 ms. The
  idmapped home shows as uid 1000 on the host, which is `deploy` here.
- A reboot comes back in 14 s on the new generation (kernel 6.18.59, TDX
  active). Tenants don't autostart.
- The first deploy took about 25 minutes: 10 copying 6,300 `.drv` files
  through a jump host, about 8 compiling `maple-proxy` on 2 vCPUs, and
  the rest substituting 2 GiB. Incremental deploys take 20 s.
