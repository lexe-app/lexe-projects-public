# lexe.bot: the public part

lexe.bot is an AI agent with its own computer, and only the agent's user sees
the agent's data.
lexe.bot's daemon, `lexebot`, runs on a lexe.cloud host or on the user's own
machine.
What the user's devices and `lexebot` share is sealed under keys only the user
holds, and signed by whichever device or `lexebot` wrote it.
This directory holds the code that runs in those places and on the user's
devices, and the code is public so that anyone can check what it does with
their data.

## Guide to this directory

- `core/`: `lexe-bot-core`, the types `lexebot` and the clients share: keys,
  signed and sealed records, the chat log and the API.
  The crate does no I/O and builds for wasm32.
- `agent/`: `lexe-bot-agent`, the agent's loop over an OpenAI-style chat
  completions endpoint, the agent's tools, and the computer that the tools act
  on.
- `lexebot/`: the `lexebot` binary: the daemon (`lexebot run`), the tool
  server (`lexebot computer`), and the CLI.
- `client/`: `lexe-bot-client`, the core under the web client and the app:
  keys, sync and the agent session. `client/README.md` is for a UI's author.
- `wasm/`: `lexe-bot-wasm`, the client for browsers, through wasm-bindgen.
- `web/`: the web client, a Svelte app over `wasm`.
- `app/`: the Flutter app, for iOS, Android, macOS, Linux and Windows.
  `app-rs/` is the client behind UniFFI, `app-rs-codegen/` generates the
  client's Dart bindings, and `app_rs_dart/` holds the bindings.
- `fixtures/`: data that the web client's tests and the app's share.

The crates are in the repository's Cargo workspace (`../Cargo.toml`), with
lexe.cloud's crates (`../lexe-cloud/`), some of which these crates use.
The app's two crates are instead a workspace of their own, rooted at `app-rs/`.
Run these from this directory, with `rustup`, Nix, `jq`, Node for `wasm-smoke`
and the web client, and Flutter for the app:

```sh
just ai-rust-ci                  # check, format, docs, clippy, wasm32, app-rs
just cargo-test                  # the tests
just wasm-build <dir>            # the browser client's module and bindings
just wasm-smoke                  # drive the fake client through a chat in Node
just wasm-bench                  # time reading 100,000 records in wasm
just web-dev                     # the web client on the fake, under Vite
just web-check                   # its lint and format check
just web-typecheck               # its type check
just web-test                    # its tests
just app ci                      # the app's local CI
```

## lexebot

`lexebot run` is one *home* of the user's account.
A home reads the account's log, answers the requests that the user's devices
write there, runs the agent's turns, and keeps the routines.
A cloud home runs on a lexe.cloud host, set up by `lexebot.nix` in
`../lexe-cloud/nix/modules/`.
"Verify a host" in `../lexe-cloud/README.md` describes how to check what a
host runs.
A machine home runs on the user's own Mac or Linux machine.

### On a machine

```sh
nix build --impure --expr 'let lock = builtins.fromJSON (builtins.readFile ../lexe-cloud/flake.lock); in (import ../lexe-cloud/nix/pkgs { pkgs = import (builtins.fetchTree lock.nodes.nixpkgs.locked) { }; }).lexebot'
# Install result/bin/'s files together, then:
lexebot login     # make this machine a home, approved on a signed-in device
lexebot status    # the service, the home, its sandbox and its model
lexebot chat      # a chat in the terminal
lexebot --help    # the rest: logout, uninstall, update, pair, send, logs...
```

The package holds `lexebot`, Tinfoil's `tinfoil-proxy` beside `lexebot`, and
the proxy's licences, source and patch.
The service is a launchd agent on macOS, which logs to `lexebot.log` in the
state directory (`~/.lexe-bot/`), or a systemd user unit on Linux, which logs
to the journal and stops when you log out, unless `loginctl enable-linger`
keeps your user manager running.
Without the account's password, `lexebot logout` can't retire the home, so
retire the home from another device, then run `lexebot uninstall` and remove
the state directory and any keychain item.

With Tinfoil, the default provider, `tinfoil-proxy` checks Tinfoil's enclave
before any turn reaches the enclave.
`lexebot` runs the proxy that `LEXEBOT_TINFOIL_PROXY` names, or else the proxy
beside `lexebot`, and never a proxy on the `PATH`.
The proxy and its directory must belong to `lexebot`'s user or root, and
nobody else may write them.
The service doesn't get `LEXEBOT_TINFOIL_PROXY`, so it runs the proxy beside
`lexebot`.
The proxy starts with an empty environment, so a machine that reaches the
internet only through an HTTP proxy can't use Tinfoil.
A `lexebot` built with Cargo has no proxy beside it, so build a proxy for
`LEXEBOT_TINFOIL_PROXY` to name:

```sh
nix build --impure --expr 'let lock = builtins.fromJSON (builtins.readFile ../lexe-cloud/flake.lock); in (import ../lexe-cloud/nix/pkgs { pkgs = import (builtins.fetchTree lock.nodes.nixpkgs.locked) { }; }).tinfoil-proxy'
export LEXEBOT_TINFOIL_PROXY=$PWD/result/bin/tinfoil-proxy
```

### Where `lexebot`'s secrets rest

`lexebot login` keeps the keys the home needs and a home key of its own,
and never the account's agent secret, seed or key.
On macOS the keys rest in the login keychain, in an item that trusts only the
`lexebot` that made the item, so another program gets the keys only if you
allow that program in a dialog that asks for your login password.
The keychain treats all releases as one program, but any other build raises
the dialog as it starts, so allow only the dialog that a `lexebot` you just
built or installed raises.
On Linux the keys rest in files that only the user can read.
Either way, root can read the keys, and so can a program that can read
`lexebot`'s memory.
`lexebot` replaces its own secrets and the user's secrets with a marker in
all it stores, streams or sends to the model.

### The sandbox

On a machine, the agent works in `$HOME` as the user that runs `lexebot`, with
the user's files, network and tools.
The agent's commands run in a sandbox, which is Seatbelt on macOS and
bubblewrap on Linux.
Bubblewrap needs unprivileged user namespaces, which Ubuntu 23.10 and later
restrict with AppArmor, and Docker's default seccomp profile refuses.
`lexebot` runs only a `bwrap` the user can't replace, so `lexebot` runs no
`bwrap` from a single-user Nix store.
If the sandbox can't run, or doesn't hold when `lexebot run` probes it, the
sandbox is off.
Then `lexebot status` shows why, and every call that runs a program needs
approval, whatever the mode.

A command in the sandbox can't:

- reach `lexebot`'s state directory, memory or socket, which answers approvals,
  nor write `lexebot`'s binary;
- gain rights through a set-user-ID program such as `sudo`;
- start a process outside the sandbox through the user's tmux servers on
  the servers' default sockets, on macOS through launchd
  (`~/Library/LaunchAgents` too), `open` or Apple events, or on Linux
  through the user's service manager, session bus, `~/.config/systemd`,
  `environment.d` or `autostart`;
- on Linux, reach other processes through `/proc`, nor trace other processes.

The sandbox doesn't stop a command from:

- acting as the user, with the user's files, network and credentials;
- leaving code that the user's own programs run later: a shell's start-up
  files, git hooks, `.envrc`, or a `lexebot` earlier on the `PATH`, which
  would catch the password at the next login;
- using a server that runs commands for the command: tmux on another
  socket, screen, Docker, or ssh once the command adds a key to
  `~/.ssh/authorized_keys`;
- on Linux, typing into other windows on X11, or replacing a link through which
  the service runs `lexebot`;
- on macOS, making the keychain show a dialog for the login password, to give
  the command `lexebot`'s item.
  A released `lexebot` never raises that dialog, so deny access in that dialog.

Nor does the sandbox stop root, the user's other accounts, or a debugger the
user runs.

### Releases

A release is named by lexe.bot's version and the first 12 hex digits of the
release's commit, as in `0.1.0-27347bf13d3d`.
`lexebot --version` shows the release's name, or that the build is not a
release.
Lexe's CI signs a release for macOS with Lexe's Developer ID and hardened
runtime, under the identifier `bot.lexe.lexebot`.
`lexebot update` replaces a release that lexe.bot's installer installed with
a newer release, once it has checked the manifest's signature by a release
key built into `lexebot`, the download's size and SHA-256, and that the
download runs.
A machine home on a release downloads newer releases each day, and restarts
into a newer release when a device requests the restart.

### Without the backend

`lexebot/examples/fake-backend.rs` serves the tests' fake backend, and
describes how to try `lexebot` against the fake backend.
The agent acts in `$HOME`, so on Linux give `lexebot run` a scratch `$HOME`.

## License

Like the rest of this repository, this directory is under the PolyForm
Noncommercial License 1.0.0 (`../LICENSE.md`), unless a file says otherwise.
`agent/THIRD-PARTY.md` has the notices of the code taken from Pi.
`tinfoil-proxy` is Tinfoil's program, under Apache-2.0, with Tinfoil's verifier
built in, under AGPL-3.0-or-later.
`lexebot` runs `tinfoil-proxy` as a separate program, and never links the
proxy.
`tinfoil-proxy.LICENSE` holds the licences of the proxy and of each Go module
in the proxy, and `tinfoil-proxy.SOURCE` names the commit from which the proxy
is built.
