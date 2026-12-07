# lexe.bot: the public part

lexe.bot is an AI agent with its own computer, where only its user can see
the data.
Its daemon, `lexebot`, runs on a lexe.cloud host or on the user's own machine,
and everything the user's devices and `lexebot` share is sealed under keys only
the user holds, and signed by whichever of them wrote it.
This workspace is the code that runs in those places, so that anyone can read
it and check what it does with their data.
The private side (control plane, web client, app, docs) is in
`../../lexe-bot/`; the build spec is `../../lexe-bot/doc/SPEC.md`.

- `core/`: `lexe-bot-core`, the types shared by `lexebot`, the clients and the
  control plane: ids, key derivation, signed and sealed records, the chat log
  and its model, the API's models and the agent session.
  No I/O; it builds for wasm32, so the web client runs the same code.
- `agent/`: `lexe-bot-agent`, the agent `lexebot` runs: the interfaces it
  drives an agent through (the harness that runs a turn, and the computer
  its tools act on), and their implementations:
  - `AgentHarness`, a loop of our own over an OpenAI-style chat completions
    endpoint, which runs each turn from the chat's path in the log alone;
  - the tools it calls (`read`, `shell`, `edit`, `write`, `search`, `list`,
    and `ask_user`, which asks the user to choose and ends the turn), behind
    a `Tool` trait that `lexebot` implements for its own: mail and calendar,
    routines, memory, skills (`read_skill`), the web (`web_search`,
    `read_page`), `show_pictures`, which shows the user pictures of the web,
    `show_products` and `show_order`, which show products and an order as
    cards, a cloud home's browser (`browser_open`, `browser_read`,
    `browser_tabs`, the acts `browser_click`, `browser_type`,
    `browser_choose`, `browser_key`, `browser_back` and `browser_upload`,
    and `browser_hand_over`, which hands the page to the user for a sign-in
    and ends the turn), and the user's secrets on a cloud home
    (`secret_request`, and `shell` with `secrets`);
  - `LocalComputer`, this machine, and `RemoteComputer`, a client of the
    tool server (`serve`) that runs inside a cloud home's container.

  The tools' descriptions, schemas and output limits, and the system and
  summary prompts, are ported by hand from the Rust port of Pi in Maple's
  repository, at the revision `agent/THIRD-PARTY.md` names; nothing of it
  is a dependency. To follow upstream, diff `apps/maple-agent/crates/` from
  that revision to the new one, port what changed in the parts we took
  (`pi-coding-agent/src/tools/`, `system_prompt.rs`, `compaction.rs`), and
  update the revision.
- `lexebot/`: `lexebot`, the `lexebot` binary: the daemon (`lexebot run`), the
  tool server (`lexebot computer`), and the CLI that talks to a running daemon.
- `client/`: `lexe-bot-client`, the clients' core.
  The web client and the app are UIs over it: they send it the user's intents,
  and render the view models in the updates it streams.
  Keys, the log's replica, sync, the agent session and markdown parsing all
  live here, and it builds natively and for wasm32.
  With the `fake` feature, `Client::fake` serves an in-memory account and a
  scripted agent, for building UIs with no server.
  `client/README.md` is the guide for a UI's author.
- `wasm/`: `lexe-bot-wasm`, the client for browsers, through wasm-bindgen.
  `src/types.ts` declares every intent, update and view model; a test
  generates it from the Rust types and fails while it is out of date.

The crates form their own Cargo workspace with their own lockfile, separate
from the private one at the repo root, and use lexe.cloud's
(`../lexe-cloud/`) by path.
`just lexe-bot public ai-rust-ci` from the repo root checks it, including
that what the web client runs builds for `wasm32-unknown-unknown`.
`just wasm-build <dir>` builds the module and its bindings into `<dir>`,
`just wasm-smoke` drives the fake through a chat from Node, and
`just wasm-bench` times reading a replica of 100,000 records in wasm.

## Unattended wakes

A routine on the cloud home has to run while every one of its user's devices
sleeps.
For that, a device leaves the cloud home's host secret with lexe.cloud's key
service: a *deposit*, sealed to a key host that the device verified as it
verifies any host (`client/src/remote/unattended.rs`; lexe.cloud's key
service is described in `../lexe-cloud/README.md`, "The key service").
A device deposits only while the user wants homes to work with nobody
present (`settings.unattended` in the log), and only if it saw the cloud
home's disk open.
Which key host holds the deposit, and until when, is a `deposit` record in
the account's signed log, so every device sees it and any of them can take
it back.

What a deposit lets whom do:

- At the cloud home's alarm, lexe.bot's backend asks lexe.cloud to wake its
  desktop with nobody present. lexe.cloud's key host verifies the desktop's
  host, as a device would, and releases the host secret to it, sealed, and
  `lexebot` starts with the config the deposit carries. `lexebot` runs only
  what the signed log asks of it: the routines that are due by its own clock,
  each occurrence once.
- It costs the user credit: the desktop's compute until it idles, and the
  models its routines use. An account without credit is not woken.
- A deposit expires 30 days after it was made, and devices make it again
  past half that. The key service releases it at most 6 times an hour.
- When lexe.cloud updates its hosts, its key host hands every deposit off
  to the next, and signs a link to it, which a device follows to move its
  record of the deposit there; it can still be taken back. A key host that
  goes with no handoff takes every deposit with it: routines stop until one
  of the account's devices connects once, and leaves the deposit again. The
  copy on the old key host lasts until it expires, and can't be taken back;
  a device's settings show it until then.
- Deleting the account takes the deposit back first, as lexe.cloud keeps a
  deleted user's deposit until it expires.

A malicious or broken lexe.bot backend can have lexe.cloud start `lexebot` up
to 6 times an hour, at times it picks. That spends the user's credit, on
compute until the desktop idles and on models for the routines that are
due. It can't get the host secret, read the log, sign a request, or run a
routine off its schedule. It can use up the hourly limit, as it can already
withhold a record, such as a routine's disable.
A malicious lexe.cloud control plane gets from a deposit what its own web
client's would give it: an attested host of its choosing to release the
secret to, 6 times an hour, until the deposit expires.
A deposit made by lexe.bot's client also names the `lexe-bot` service. So a
release that the control plane begins itself, with no sponsor asking, also
starts `lexebot`, and spends lexe.bot credit.
The service's config is sealed, so the control plane never reads it.

## lexebot

`lexebot run` is one home of the account.
It reads the log, answers each request devices write there for it, once and
in the log's order, runs the harness's turns, and keeps the routines.
Before the model reads a message, the home puts the message's attachments on
its computer, at `uploads/<the first 8 hex digits of the blob's hash>/<its
name>`; a turn whose files it can't put there fails, saying which and why.
It keeps nothing the log doesn't have, except a machine home's paired devices
and a replica of the log's ciphertext, as a cache, so a home killed anywhere
picks up from the log.
A stop is not in the log, so a home killed after a stop reached it, and
before the stopped turn ended, goes on with the turn when it starts again.
Nor is a home that stops cleanly, as when lexe.cloud puts an idle desktop
to sleep, the user stopping its turns: a running turn stays open in the
log, and its chat shows as running, until the next start goes on with it;
a tool call cut off then gets a result that says it was interrupted.
While a turn that can go on by itself is open, a cloud home that stops
leaves its alarm at once, so that it is woken again to finish; one that
waits at its gate for the user's approval leaves none.
lexe.cloud doesn't see a home's use, so a cloud home says it is in use,
`home/busy`, within 10 seconds of coming into use and each minute after,
and the backend keeps its desktop from sleeping idle meanwhile: while a
turn runs, but not while one waits at its gate, while a connect flow is
open, and for 2 minutes after a person acts: a request a device writes,
or a session's `focus`, `typing`, `stop`, connect or file message.
Watching a chat isn't acting, so an open tab nobody touches keeps no home
in use; the composer gaining focus again, as when its window does, is.
Its host's journal is kept in memory, where nobody reads it, so a cloud
home also tells the backend how long each start took, `home/timings`,
once: the milliseconds to each of its steps, numbers alone. Likewise a
model request that waited over 20 seconds for its answer to begin,
`home/slow`, a minute apart at most: the model's id, the milliseconds to
the response's headers and its first byte, how long it waited, and how
the wait ended.
A routine runs as a request the home writes with `run` naming the
occurrence, so the log has each routine's last run, and a home that was
down runs once what came due meanwhile: the latest occurrence it missed.
The agent's skills, its methods for tasks such as shopping, are files in
`lexebot/src/skills/`, built into `lexebot`: a new chat's prompt lists
them, each with when to read it, and `read_skill` gives one whole.

The log only grows.
Every read of the backend's log, at start and at each reconnect, starts
again at the last record the home read: a backend whose log no longer
reaches it, or has another record there, makes the home halt.
It runs nothing then, and keeps its replica.
It says why in its log, and in words for its user in `lexebot status` and
the `status` it sends its clients.
A client's `start_over` starts a halted home over, and a home that hasn't
halted refuses it: the home stops, forgets what it read, and starts again
in the same process, reading the backend's log anew and taking it as it is.
Removing the replica by hand (`rm ~/.lexe-bot/replica`) starts a machine
home over too, at its next start.
A replica is stamped with the version of the reader that wrote it: a
`lexebot` that reads the log differently, newer or older, starts it over
too, but holds the backend to the last record the old one had.
The stamp also names the log's epoch, which an empty replica takes from
the home's first read, as a cloud home does each time it starts.
A cloud home keeps no replica, but a mark on its computer of how far it
read, in `~/.lexe-bot/log-mark-0` and `-1`, written in turn: the last
record's sequence number and a hash chained through every record to it,
signed with a key derived from the agent secret.
It writes the mark before it runs a tool, as a machine home's replica holds
the call by then, and as it stops; starting over writes both slots empty.
As it starts, it writes nothing and runs no tool, and shows its computer
as starting, until the computer answers: then it halts unless the log
reaches the mark and hashes to it there.
Meanwhile a turn may ask the model for its first response, built from the
log as read, and stream the words, but stores none of it before the check.
A computer with no mark that verifies starts it as a new reader.
A backend whose reads don't go on from that record without a gap, or whose
live log sends what isn't a record or a keepalive, is broken: the home
says so in `lexebot status`, and reconnects with backoff.

A home signs what it writes with its home key, which the log's `home`
record for it names: a cloud home's derives from the agent secret, and a
machine home's is its own, so that a cloud host, which holds the agent
secret, can't write as it.
It refuses to start if the log names no key for it, or another.
It acts only on what the reducer accepts: requests signed with the account
key, and its own.
`lexebot status` counts the records read that no writer signed, or that don't
open, which only a writer's bug or the server's tampering makes.
The replica keeps such a record's hash alone, and a machine home that has
read more than 10,000 of them (`lexebot run --max-unauthentic <n>`) halts, as
does one whose replica the log would take past 2 GiB (`lexebot run
--max-replica-bytes <n>`), above the backend's default quota for an
account's log.
What the backend sends is capped before it is decoded or kept: each body,
and each message of the live log and the relay.
A backend that sends more is broken, and the home connects again later; a
read too long is asked for again with fewer records, down to one, which
always fits.

It starts in one of two ways:

- As a lexe.cloud tenant service (the cloud home), when hostd sets
  `$CREDENTIALS_DIRECTORY`.
  The agent secret is in `secret`, hex, and the config in `config`, JSON:
  `config_version`, `backend_url`, `home`, `account` and `account_pk`.
  `LEXE_BOT_PROVIDER_URL` is the provider's URL, which the host's image
  names, never a client or the server; without it, the home doesn't start.
  `LEXE_BOT_SEARCH_URL` is where it searches, which the image names too: the
  host's second `tinfoil-proxy`, pinned to Tinfoil's search enclave, at an
  http URL to a loopback address. Without it, or with any other URL, which
  the home logs, a search says web search isn't available on this computer
  yet.
  `LEXE_CLOUD_TENANT_ADDR` is the tenant's container, whose tool server
  (`lexebot computer --listen 0.0.0.0:3300`) is its computer.
  `LEXE_BOT_TOOL_SERVER_PORT` moves the tool server from 3300, as when the
  tenant's container is the machine that runs everything else, in a dev stack.
  The tool server has no authentication, so it listens on loopback unless
  told otherwise.
- On the user's machine (a machine home), from its state directory,
  `~/.lexe-bot/` or `--state-dir`, which `lexebot login` makes (below):
  `config.json`, whose `provider_url` is the provider's URL,
  `paired.json` (the paired devices), `replica`, `lexebot.sock`,
  the local socket, which only the machine's user may open, and the home's
  secrets, the agent secret and the home key.
  On macOS those are in the login keychain; elsewhere they are in `secret`
  and `home-key` in the state directory (each hex, mode 600).
  A socket's path binds only up to 103 bytes on macOS, or 107 on Linux, so
  `login`, `install` and `run` refuse a state directory whose `lexebot.sock`
  path is longer.
  The agent works in `$HOME`, and its commands run as that user too, in a
  sandbox that keeps them from what `lexebot` keeps (below).
  Nothing `lexebot` was given in confidence is in their environment, and its
  file tools and `search` refuse the places the sandbox protects.
  While the sandbox is off, every call that runs a program, `search`,
  `read_page`, `show_pictures` and `show_products` as well as `shell`, asks
  for approval
  on a machine, even in `auto` mode, as `lexebot status` says; a cloud
  home's commands run in the tenant's container, and ask as the mode says.

Nothing a home holds in confidence leaves it: the agent secret, the home
key and the keys derived from them, the provider's key, the paired
devices' keys and the user's secrets are each replaced with a marker in
every node it stores or streams, and in every request to the model.
That, with the guards above, stops what an ungated tool, an accident or a
naive injection would carry out, and the sandbox keeps a command from
reading those secrets to encode them; where it is off, a command run with
approval still can.

Every model request goes through `lexebot`'s tap, which picks a model the
provider serves, retries what may pass, and counts the tokens for
`home/usage`.
It keys the provider's prompt cache per chat, with a hash of the cache
secret and the chat's root node id, so that the provider sees no secret.
Each request also names the account's cache namespace, Tinfoil's
`user_cache_secret`: the cache secret's hash under a label of its own, the
same for every home of the account.
Keys of different accounts may share an organization at the provider, so
that namespace is what keeps one account's cache from another's; a host's
proxy passes it through.
A model `lexebot` knows answers in up to 16k tokens, and its chats compact at
96k; any other, 4k and 24k.

A machine home whose provider is Tinfoil's, `https://inference.tinfoil.sh/v1`,
which `lexebot login` names unless given another, checks the enclave that
serves the model before a turn reaches it, as a cloud home's host does.
It runs Tinfoil's `tinfoil-proxy`, of the version lexe.cloud's image pins
and patched only to refuse requests from web pages, as a child process with
an empty environment, so a machine that reaches the internet only through an
HTTP proxy can't use a Tinfoil home yet.
The proxy checks the enclave's hardware evidence, that its code is
Tinfoil's signed release, and that the TLS key it answers with is the
attested one; then it listens on a loopback port of its own choosing, and
passes each request on, sealed to the enclave.
Every turn goes through it, and none reaches Tinfoil otherwise.
A turn sent as the proxy starts waits for its check; while the check has
failed, each turn fails at once, saying "The model's enclave couldn't be
checked:" and why.
`lexebot` runs the program that `LEXEBOT_TINFOIL_PROXY` names, or else the
`tinfoil-proxy` beside its own executable, never one on the `PATH`.
It refuses a program, or a directory that holds it, that a user other than
its own or root owns, or that the user's group or others can write.
It starts the proxy as it starts, waits up to a minute for its check, and
starts it again whenever it exits, with a backoff that grows while its
starts fail.
The provider's key stays in `lexebot`'s requests, so the proxy holds nothing
of the user's: the agent's commands can reach its port, but gain from it
only a way to Tinfoil, which they have anyway.
The proxy stops with the home, and on Linux dies with `lexebot`, however
that dies.
macOS has no such signal: launchd kills the proxy as the service's
`lexebot` exits, however it exits, as a terminal's Ctrl-C does with one run
by hand; but a `lexebot` run by hand and killed with SIGKILL leaves it
running, idle, until it next writes a line to its log.
A home on any other provider runs no proxy, and nor does a cloud home, whose
host runs it as a service.
`lexebot status` says which: "the model's enclave is checked by
tinfoil-proxy 0.2.3", or why not.
That is the version the proxy says it is, once it has checked the enclave.
A proxy that says another version, or none, isn't used, and each turn fails
saying so.

A machine home on Tinfoil runs a second proxy, as it runs the first, for its
searches, pinned with `--host websearch.tinfoil.sh --repo
tinfoilsh/confidential-websearch` to Tinfoil's search enclave.
No turn waits for it: while it checks the enclave, or once its check has
failed, a search says web search isn't available for now, and why.
`lexebot status` doesn't report it.
A machine home on any other provider has no `web_search`.

Clients reach it through the backend's relay, in agent sessions, or on a
machine through the local socket.
A home holds at most 64 relay sessions, of which at most 16 may not yet
have passed their `Auth`, which each must within 10 s; an `Open` past
either cap is closed at once.
A connection to the local socket must say something within 10 s.
The local socket speaks the session's messages as JSON lines, plus `submit`
(a request the home writes as its own, of itself only), `pair`, `chats`,
`path` and `logs`, which only the CLI sends.
The CLI: `lexebot login`, `logout`, `install`, `uninstall`, `status`, `pair`,
`chats`, `chat [id]` (a chat in the terminal, with `/stop`, `/approve` and
`/deny`), `send [--chat id] <text>` and `logs`.
`RUST_LOG` sets the daemon's log levels.

### On a machine

`lexebot` goes with `tinfoil-proxy` and the proxy's licence files beside it,
as lexe.cloud's `lexebot` package puts them in its `bin/`.
From the repo root, this builds the package for this machine into
`result/`:

```sh
nix build --impure --expr 'let lock = builtins.fromJSON (builtins.readFile ./public/lexe-cloud/flake.lock); in (import ./public/lexe-cloud/nix/pkgs { pkgs = import (builtins.fetchTree lock.nodes.nixpkgs.locked) { }; }).lexebot'
```

Install the four files together: the service, too, runs the proxy beside
`lexebot`, as `LEXEBOT_TINFOIL_PROXY` doesn't reach it.
The proxy is Tinfoil's, under Apache-2.0, and builds in Tinfoil's verifier,
under AGPL-3.0-or-later; it is a program of its own, which `lexebot` runs and
never links.
`tinfoil-proxy.LICENSE` holds the licence texts of the proxy and of each Go
module it builds in, and `tinfoil-proxy.SOURCE` names its repository and
the exact commit it is built from.

`lexebot login` makes the machine a home of the account, as a device of the
account would.
It asks on the terminal, never in an argument or the environment, for the
account's email or number and its password, and by email for the code the
backend mails there, as a client does; when the backend says it kept that
mail instead of sending it, it says where the backend shows it.
It opens the account's seed and derives from it the account key and the
agent secret.
By number, it checks that the backend unlocked the account asked for; by
email, it learns the account's number from the backend.
The home's config keeps that number, by which logout and a resumed login
sign in, with no code.
Then it makes the home's id and key, records the login in `login.json`,
keeps the agent secret and the home key, records that it kept them, tells
the backend of the home, writes the log's `home` record for it, named after
the host unless `--name` says otherwise, signed with the account key, and
writes `config.json` last, so that no `lexebot run` starts a home the log
doesn't name.
It writes `login.json` and `config.json` whole or not at all, even across
a crash; a login a crash cut short before it kept the secrets is undone at
the next `lexebot login`, and a `config.json` that doesn't parse beside
`login.json` is that login's, which then finishes.
A login that fails once the backend may have heard of the home removes
nothing, as the log may name the home with the only key it has; the next
`lexebot login` asks for the password again and finishes it: it reads the log
first, and is done if the log has the home's record; only if it lacks it
does it tell the backend of the home again and write the record.
One the backend surely refused, while nothing names its home, removes what
it made, and asks the backend to forget the home.
If the log can't be read, the login stays unfinished.
It keeps neither the seed nor the account key, so a running home never
holds them; they live only in that short process, which can't dump core
(nor, on Linux, be attached to by the user's other processes), until it
exits.
`--backend` and `--provider` name lexe.bot's backend and the model provider,
staging's and Tinfoil's unless given; each takes https, or plain http only
on this machine, and login and logout show them before they ask for the
password.
`lexebot` follows no redirect from either, which would send a request's body,
the auth secret or a prompt, on to wherever it names: a redirect is an
error.
A machine that is already a home says so, and changes nothing.
Login and logout lock the state directory while they work in it, so a
second one there at the same time is refused.

`lexebot logout` shows the home's name, as the log has it, and its backend,
then asks for the password again, as only a device may write a `home`
record.
It retires the home only if the log names it as a machine home with this
machine's home key, so that a `config.json` changed outside `lexebot` can't
have it retire another home.
If this machine can't read the home's secrets, nothing shows that the home
is this machine's, so logout asks for no password and retires nothing: it
removes the service, stops the `lexebot` that runs the home, removes what
`lexebot` keeps here, the keychain item too if it can, and exits non-zero,
saying that the home still shows in the account, for a device signed in
to it to retire.
If the backend says, as logout reads the log, that the account was deleted,
there is nothing to retire: logout asks for no password, removes the
service, stops the `lexebot` that runs the home, and removes what `lexebot`
keeps here.
One `lexebot run` runs a home: it holds `run.lock` in the state directory for
as long as it runs, and a second one exits at once, cleanly, so that a
service doesn't start it again, and leaves the first's socket alone.
One with no home in its state directory, as after the account's deletion,
exits at once, cleanly, too, so that a service left installed only says so
at each start.
Logout removes the service, stops the `lexebot` that answers on the home's
socket, and proves that none is left by taking `run.lock` itself; it
fails, changing nothing more, if it can't within 30 s.
Then it retires the home in the log, has the backend forget it, so that it
no longer counts against the account's quota, and removes the home's
secrets and its state directory.
A login left unfinished is logged out the same way.
A home the log shows retired, by this machine's logout or another device,
doesn't start, and a running one stops as soon as it reads that it is.
A home whose account was deleted stops as soon as the backend says so,
answering a request or closing the live log or the relay, and asks it
nothing more.
A machine home then removes its secrets, the keychain item too if it can,
`paired.json`, its replica and `config.json`, keeps the state directory,
`service` and `lexebot.log`, and exits cleanly, so that its service doesn't
start it again; `lexebot login` makes the machine a home again.
A cloud home only stops: its credentials are hostd's.
A home whose account has no credit left doesn't exit for it: `lexebot run`
tries its start again after 5 s, then twice as long each time up to a
minute, so that it starts within a minute of the user paying.
Each wait is cut short at random by up to half, so that homes that wait
together don't all try at once.
Meanwhile `lexebot status` says that it waits for credit, and the CLI's
other commands fail saying so.
A home whose key the backend refuses can't tell a deleted account,
whose keys are dropped after 30 days, from a fault. So it forgets
nothing and doesn't exit: it offers the key again after 30 s, then
twice as long each time up to 15 minutes, each wait cut short at random
by up to half, and `lexebot status` says that the backend refuses its
key.
A running home offers a refused key no more often.
A start that can't reach the backend to read the log, or whose read it
answers 408, 429 or 5xx, as past the account's budget for reads, doesn't
exit either: it reads on from the last record read after a quarter of a
second, then twice as long each time up to 30 s, each wait cut short at
random by up to half, and `lexebot status` says that the log can't be
read for now.
A start that the backend fails otherwise exits, for the service to start it
again.
A home whose account or password is lost can't be retired from the machine;
another device retires it, and `lexebot uninstall`, then removing the state
directory and the keychain item by hand, forgets it here.
A backend without that route yet keeps its record of a retired home.

Where the secrets rest, and what that keeps out:

- macOS: the login keychain, as a generic password whose service is
  `lexe.bot` and whose account is the home's id.
  Its access list trusts the `lexebot` that made it, by its code signature's
  designated requirement: any other program of the user that asks for it,
  `security find-generic-password` included, gets it only if the user allows
  it in a dialog that asks for their login password.
  So a program can't read it silently, but one can ask, and a user who
  allows it gives it away.
  A release's requirement names its identifier and Lexe's team alone, so
  each release reads the item an earlier one made, with no dialog.
  Any other build's requirement is its code's hash, so a `lexebot` built
  anew is another program, and asks the same way when it starts, in a
  dialog that names `lexebot`; so does the first release to start on a home
  that such a build logged in.
  The item's label says that `lexebot` never asks for it, as a release
  doesn't for an item that a release made.
  So allow only the dialog that a `lexebot` you just built or installed
  raises as it starts, as a command could name a program of its own
  `lexebot`.
  A `lexebot run` the keychain refuses says why in its log and exits cleanly,
  so its service doesn't start it again, and ask again, until the next login
  or `lexebot install`.
  The data protection keychain, which takes no dialog, needs an entitlement
  that only a signed app can have.
  Outside the tests, the keychain is the only place `lexebot` on macOS reads a
  home's secrets from: a program of the user could put a `secret` and a
  `home-key` of its own in the state directory, which would skip the
  keychain and the check below.
  The item also holds the hash of the bytes login wrote to `config.json`,
  with the state directory's real path: `config.json` is a plain file any
  program of the user can change, as to name another backend or provider,
  or copy from another home's state directory on the same Mac.
  So `lexebot run` refuses a config that differs, or sits in another
  directory, and `lexebot status` says it was changed.
  `lexebot logout` still logs the home out with the account's password,
  once it has said that the config was changed and named the backend the
  password goes to, and reads nothing from that backend before.
  As the hash is of the bytes, a later `lexebot` that serializes the config
  otherwise still takes the file an earlier one wrote.
- Linux: files only the user can read.
  The Secret Service answers any program of the user over its session bus,
  without asking, so it would add nothing, and so would a hash of the
  config: whoever can change `config.json` can read the files beside it.
- Anywhere, the files and the keychain item both yield to root, and to a
  program that can read `lexebot`'s memory.
  `lexebot run` and `lexebot status`, which read them, can't dump core either,
  and on Linux the user's other processes can't attach to them.

On macOS, `lexebot`'s binary has a `__RESTRICT,__restrict` section, so dyld
loads no library that `DYLD_INSERT_LIBRARIES` or the like names into it;
otherwise any program of the user could run its code inside the binary the
keychain's item trusts, or have the service do so at its next start.
A debugger can still attach to a build without hardened runtime, once an
administrator allows it, or at once in Developer Mode; a release is signed
with hardened runtime, which keeps it out.

`lexebot install` installs a user service that runs `lexebot run` for the state
directory whenever the user is logged in, and starts it again 30 s after it
fails: a launchd agent in `~/Library/LaunchAgents` on macOS, whose output
goes to `lexebot.log` in the state directory, and a systemd user unit in
`~/.config/systemd/user` on Linux, whose output goes to the journal.
The service runs a release from lexe.bot's installer by its link,
`~/.local/bin/lexebot`, which an update moves to each release it installs,
and any other `lexebot` by the path it was invoked as, made
absolute with its links kept, so that it follows a package manager's link
through an upgrade.
It runs with the `PATH` that `lexebot install` ran with, so that the agent's
commands find the user's tools; `lexebot status` says when its program is
gone, and install again after moving `lexebot`.
`--service` names it, `bot.lexe.lexebot` on macOS and `lexebot` on Linux
unless given, so that two homes can have two; the state directory records
the name, which `uninstall`, `logout` and `status` then use, and a new
install replaces the home's earlier service.
A name is one label of letters, digits, `.`, `-` and `_`, and `lexebot` leaves
alone a service of its name that runs anything but this home.
A systemd user unit starts with the user's first session and stops with the
last, unless `loginctl enable-linger` keeps the user's manager running.
`lexebot uninstall` stops and removes it, and leaves the home logged in.
`lexebot status` says whether the service is installed and running, then what
the running home says, or that it waits for credit.
Windows has no service yet, nor anything else of `lexebot`'s.
A machine that runs `lexebot` under its earlier name, `botd`, keeps its home:
the state directory is the same, and nothing in it moves.
Install `lexebot` and run `lexebot install`, which replaces the home's
service, `bot.lexe.botd` or `lexe-botd`, whose name the state directory
records, as it replaces any earlier service of the home.
Until then that service runs `botd`, which holds the home: `lexebot run`
exits, and the CLI finds no daemon on `lexebot.sock`.
On macOS the home's keychain item trusts the `botd` that made it, and its
label still says that `botd` never asks for it: allow the dialog that the
`lexebot` you just installed raises as it starts.
`botd` leaves behind its binary, and in the state directory `botd.log` and,
if it was killed, `botd.sock`, which go when the home logs out.
To start afresh instead, `botd logout`, then `lexebot login`, makes a new
home, which each device pairs with again.

A release of `lexebot` is named by lexe.bot's version and the first 12 hex
digits of the commit it was built from, as `0.1.0-27347bf13d3d`;
`lexebot --version` shows it, or that a build, as one from source or Nix's,
is no release.
Lexe's CI signs a release for macOS with Lexe's Developer ID, with hardened
runtime and a secure timestamp, under the fixed identifier
`bot.lexe.lexebot`, which keeps the home's keychain item readable from one
release to the next ("Where the secrets rest", above).
A `lexebot` built anywhere else is unsigned, so it is never published for a
Mac.
The certificate ends on 2027-12-23.
Apple says that code signed while its Developer ID certificate was valid
still installs and runs after the certificate ends, so a release installed
by then goes on running.
The next certificate is of the same team, which a release's requirement
names rather than the certificate, so its releases still read the item with
no dialog.
lexe.bot's installer unpacks each release in
`~/.local/share/lexebot/<name>/`, links `~/.local/bin/lexebot` to its
`lexebot/bin/lexebot`, and records the origin it installed from in
`~/.local/share/lexebot/origin`.
`lexebot update` installs there the latest release of the deployment, if it
is newer than the one that runs, and refuses a `lexebot` that runs from
anywhere else.
The deployment is the home's, whose origin it records in that file, or with
no home, the one whose origin the file names.
It reads `<backend>/releases/latest.json`, a manifest that one of the
deployment's release keys, which `lexebot` is built with, must sign.
It checks the download's size and SHA-256 against the manifest before it
unpacks it, and unpacks nothing but files and directories inside the
release's own.
On a Mac with Apple silicon, a signed binary written over in place can be
killed at its next start, so it unpacks them as they are into a new
directory, which it renames into place, as the installer does.
It runs the release's `lexebot --version`, which must name the release, so
that one that can't run here is never linked; it removes a download that fails
it, and replaces one found there that fails it.
It moves the link by renaming a new one over it, then restarts the service
by installing it again, so that one installed to run a release's own path
runs the link from then on; if that fails, the link stays on the new
release, and `lexebot install` starts it.
It keeps the release it replaced, and removes older ones.
While the daemon downloads a release, it waits up to five minutes for that
to end, then takes what the daemon downloaded.

A machine home's daemon that is such a release also updates itself, but
restarts only when a device asks.
A minute after the home starts serving, then every day (an hour after a failed
check), it looks for a newer release, and downloads and checks one as
`lexebot update` does, leaving the link alone; its status then names that
release to the home's devices.
When a device asks, it moves the link, stops as on a signal, and replaces
itself with the link's `lexebot` in the same process, so the service manager
sees it run on and no unit changes.
While its home can run, nothing else restarts it.
A daemon that the backend refuses as too old, or whose log a later release
reset, can run nothing, so it looks for a newer release at once and every
hour, and restarts into it without asking.
On macOS a release starts with no dialog, as each is signed alike, but the
first release to start on a home that an unsigned `lexebot` logged in asks
once for the login keychain's password, at that Mac.

### The sandbox

On a machine, the agent's commands, and the programs `search` runs, run
in a sandbox that walls off what `lexebot` keeps and the ways to start a
process outside the sandbox, and leaves the rest: the user's files, the
network and their tools.
On macOS it is Seatbelt, through `sandbox-exec`, with a profile that
allows everything but what it denies.
On Linux it is bubblewrap (`bwrap`), which runs a command in a mount
namespace where those places are hidden or read-only; it needs
unprivileged user namespaces, which Ubuntu 23.10 and later restrict with
AppArmor, and Docker's default seccomp profile refuses.
`lexebot run` builds both, and the file tools' refusals, from one list of
places, then probes the sandbox: a command in it must see nothing of the
state directory.
If it does, or the sandbox can't run, the sandbox is off: `lexebot run` logs
why, and `lexebot status` and the `status` the home sends its clients say so.
`--no-sandbox`, for tests, turns it off too.
In `auto` mode a machine's commands, and the programs `search` runs, run
without asking only while the sandbox is in force; while it is off, each
call that runs a program asks for approval, as in `ask` mode.

A command in the sandbox can't:

- read, write, link or rename anything in the state directory, by any
  path, nor connect to `lexebot.sock`, which answers approvals;
- write `lexebot`'s binary, nor rename a directory above it or above the
  state directory;
- read `lexebot`'s memory: on Linux `lexebot run` sets `PR_SET_DUMPABLE` to 0,
  so the user's processes can neither attach to it nor read
  `/proc/<pid>/mem`, and on macOS the profile refuses other processes'
  task ports, so no debugger attaches from inside;
- reach the user's tmux servers on their default sockets, in
  `/tmp/tmux-<uid>` and under `$TMUX_TMPDIR`, whose shells would run what
  it types outside the sandbox.
  A command's own `tmux` works: commands run with a `TMUX_TMPDIR` of their
  own, under the system's temporary directory.

On macOS, nor:

- start a launchd job (`launchctl submit`, `bootstrap`), nor write
  `~/Library/LaunchAgents`, which launchd reads at login, nor replace the
  link the service runs `lexebot` by, if it is one;
- set the environment of what launchd starts later (`launchctl setenv`),
  which launchd refuses with "Not privileged to set domain environment.":
  the refusal is launchd's, not the profile's;
- open an app or a document through LaunchServices (`open`);
- send Apple events, which script other apps, a terminal among them:
  `osascript` runs, but its sends are refused, and the service that
  delivers every program's Apple events is out of reach.
  That rule is Apple's to enforce, and `lexebot`'s test of it is what shows
  that it holds on the macOS the test runs on;
- run a set-user-ID program, which the sandbox refuses: `sudo` fails with
  "Operation not permitted", as do `su`, `login`, `newgrp`, `crontab`,
  `at`, `atq` and `traceroute`, while `ping`, `mount` and `passwd` run.
  `/bin/ps`, by that path only, runs outside the sandbox, where it only
  reports processes;
- run `top`, which starts but fails with "error: while gathering a libtop
  sample": for what it shows, use `ps -Ao pid,pcpu,pmem,comm -r`.

On Linux, nor:

- reach another process's files, sockets or memory through
  `/proc/<pid>/root`, `cwd`, `fd` or `mem`, nor trace it: commands run in
  a user namespace of their own, so the kernel refuses them other
  processes' `/proc` entries and ptrace.
  Where bubblewrap can't make one, the sandbox is off;
- have `lexebot` run a bubblewrap of its own: `lexebot` runs the first `bwrap`
  on the `PATH` that the user can't replace, where neither the file nor a
  directory above it is the user's or writable by them, by its real path,
  and passes over one planted earlier on the `PATH`.
  Where bubblewrap exists only among the user's own files, as in a
  single-user nix store, the sandbox is off, as a command could replace
  it;
- reach the user's service manager, whose socket in
  `$XDG_RUNTIME_DIR/systemd` is hidden, nor the session bus, also hidden
  (`systemd-run --user`, `systemctl --user`, D-Bus activation); so the
  Secret Service, and all else on the session bus, is gone for commands;
- write `~/.config/systemd`, which holds the user's services, `lexebot`'s
  unit among them, and the environment the service manager runs them with,
  where `LD_PRELOAD` would load a library into each, nor
  `~/.config/environment.d`, which adds to that environment, nor
  `~/.config/autostart`;
- gain rights from a set-user-ID program, or a program's file
  capabilities, as bubblewrap sets no-new-privileges: `sudo` fails with
  "The "no new privileges" flag is set, which prevents sudo from running
  as root.", `su`, `login` and `newgrp` can't change identity, `passwd`
  can't change a password, and `mount`, `ping`, `crontab` and `at` fail.
  Inside, files that root owns show as owned by `nobody`.

What it does not stop:

- A command runs as the user: it reads and changes the user's files, uses
  the network and the user's other credentials.
- It can leave code that the user's own programs run later, outside the
  sandbox: a shell's start-up files, a repository's git hooks, `.envrc`,
  or a `lexebot` earlier on the `PATH` than the real one, which would catch
  the password at the next `lexebot login` or `logout`.
  They are the user's files, which the agent must be able to write.
- It can reach servers the user runs that take commands, which run them
  outside the sandbox: a tmux server on a socket elsewhere (`tmux -S`) or
  a screen server, for the shells in them; Docker, whose containers can
  mount anything of the user's; and, where the machine runs an ssh server
  (Remote Login on macOS), ssh itself, once a command adds a key to
  `~/.ssh/authorized_keys`.
- On Linux, `lexebot`'s service runs `lexebot` by the path it was installed
  with; if that is a link, a command can replace the link, which takes
  effect at the service's next start.
- On Linux with X11, any client of the display can type into the user's
  other windows, a terminal among them, and the sandbox leaves the
  display open.
- On macOS, the keychain answers a command as any program of the user: a
  command can make macOS ask for the login password, to give it `lexebot`'s
  item or another.
  A released `lexebot` never asks for the login password that way, so deny
  it; the item's label says so.
  Shutting the keychain off would break git's, gh's and Docker's
  credential helpers.
- Root, the user's other accounts, and a debugger the user runs on
  purpose.

A command runs in a session of its own, without a terminal, so it can't
type into the terminal `lexebot` runs in.
What it starts in the background keeps running once it exits, in the
sandbox, and on a cloud home until its computer sleeps, which stops it for
good. A cloud home's prompt tells the agent so.
On its timeout, or when its turn is stopped, its process group is killed,
and with it all it started but what left the group, as a daemon does.
That is the same on macOS and Linux, in the sandbox and out of it.

To try it without the backend, run the fake one that the tests use. With
`--login`, it takes a password for `lexebot login`, as the checks by hand below
do; without, it writes a machine home's state directory for it, with its
secrets in files, which only Linux's `lexebot` reads.
No model answers unless the environment has `TINFOIL_API_KEY`, and
optionally `PROVIDER_URL` and `TINFOIL_MODEL`, for the fake to give out.
Tinfoil's turns go through `tinfoil-proxy`, which `cargo build` doesn't
make: build it once, from the repo root, and name it in
`LEXEBOT_TINFOIL_PROXY`.

```sh
nix build --impure --expr 'let lock = builtins.fromJSON (builtins.readFile ./public/lexe-cloud/flake.lock); in (import ./public/lexe-cloud/nix/pkgs { pkgs = import (builtins.fetchTree lock.nodes.nixpkgs.locked) { }; }).tinfoil-proxy'
export LEXEBOT_TINFOIL_PROXY=$PWD/result/bin/tinfoil-proxy
```

The agent acts in `$HOME`, so give `lexebot run` a scratch one (on Linux):

```sh
cargo build -p lexebot --features test-utils --bin lexebot --example fake-backend
target/debug/examples/fake-backend /tmp/lexebot
mkdir -p /tmp/lexebot-home
HOME=/tmp/lexebot-home target/debug/lexebot --state-dir /tmp/lexebot run  # another terminal
target/debug/lexebot --state-dir /tmp/lexebot chat                        # and another
```

An ignored test runs a turn the same way, with a real model, through the
proxy that `LEXEBOT_TINFOIL_PROXY` names:
`cargo test -p lexebot real_model -- --ignored`.

### Checks by hand

What tests can't run, as it needs the login keychain or a macOS build:

- The keychain keeps a home's secrets, for the `lexebot` that made it only.
  `fake-backend <dir> --login <file>` serves an account whose password is
  the first line of `file`; `lexebot --state-dir <dir> login --backend <its
  URL>` then makes the item, which `security find-generic-password -s
  lexe.bot -a <home>` finds (without `-w`, which would ask to show it).
  `lexebot status` and `lexebot run` read it with no dialog, and so does the
  service that `lexebot install` starts.
  A `provider_url` changed in `config.json` makes `status` say `CHANGED`,
  `run` exit 0 at once, and `logout` say so before it asks for the
  password.
  A second `lexebot run` beside the service's says another runs the home, and
  exits 0.
  `lexebot logout` stops the service, or a `lexebot run` started by hand
  instead, and the item is gone: `security find-generic-password` exits 44.
  The keychain is found through `HOME`, so `login` and `run` need the
  user's own.

- A library in the environment doesn't load into `lexebot`.
  Build a harmless one whose constructor only writes `INJECTED` to standard
  error, and run `lexebot --version` with `DYLD_INSERT_LIBRARIES` naming it:
  only the version shows.
  `clang -dynamiclib -o inject.dylib inject.c`, where `inject.c` is
  `#include <unistd.h>` and
  `__attribute__((constructor)) static void f(void) { write(2, "INJECTED\n", 9); }`.
