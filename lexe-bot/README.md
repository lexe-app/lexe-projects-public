# lexe.bot: the public part

lexe.bot is an AI agent with its own computer, whose data only its user sees.
Its daemon, `lexebot`, runs on a lexe.cloud host or on the user's own machine.
What the user's devices and `lexebot` share is sealed under keys only the user
holds, and signed by whichever of them wrote it.
This directory is the code that runs in those places and on the user's
devices, public so that anyone can check what it does with their data.

## Guide to this directory

- `core/`: `lexe-bot-core`, the types `lexebot` and the clients share: keys,
  signed and sealed records, the chat log and the API.
  No I/O; it builds for wasm32.
- `agent/`: `lexe-bot-agent`, the agent's loop over an OpenAI-style chat
  completions endpoint, its tools, and the computer they act on.
- `lexebot/`: the `lexebot` binary: the daemon (`lexebot run`), the tool
  server (`lexebot computer`), and the CLI.
- `client/`: `lexe-bot-client`, the core under the web client and the app:
  keys, sync and the agent session. `client/README.md` is for a UI's author.
- `wasm/`: `lexe-bot-wasm`, the client for browsers, through wasm-bindgen.
- `web/`: the web client, a Svelte app over `wasm`.
- `app/`: the Flutter app, for iOS, Android, macOS, Linux and Windows.
  `app-rs/` is the client behind UniFFI, `app-rs-codegen/` generates its Dart
  bindings, and `app_rs_dart/` holds them.
- `fixtures/`: data that the web client's tests and the app's share.

The crates are in the repository's Cargo workspace (`../Cargo.toml`), with
lexe.cloud's (`../lexe-cloud/`), some of which they use, except the app's two,
which are a workspace of their own, rooted at `app-rs/`.
From this directory, with `rustup`, Nix, `jq`, Node for `wasm-smoke` and the
web client, and Flutter for the app:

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

`lexebot run` is one *home* of the user's account: it reads the account's
log, answers what the user's devices ask of it there, runs the agent's turns,
and keeps the routines.
A cloud home runs on a lexe.cloud host, as `../lexe-cloud/nix/modules/` sets
it up in `lexebot.nix`, and "Verify a host" in `../lexe-cloud/README.md` says
how to check what a host runs.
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

The package holds `lexebot`, Tinfoil's `tinfoil-proxy` beside it, and the
proxy's licences, source and patch.
The service is a launchd agent on macOS, which logs to `lexebot.log` in the
state directory (`~/.lexe-bot/`), or a systemd user unit on Linux, which logs
to the journal and stops when you log out, unless `loginctl enable-linger`
keeps your user manager running.
Without the account's password, retire the home from another device, then run
`lexebot uninstall` and remove the state directory and any keychain item.

With Tinfoil, the default provider, `tinfoil-proxy` checks Tinfoil's enclave
before any turn reaches it.
`lexebot` runs the proxy that `LEXEBOT_TINFOIL_PROXY` names, or else the one
beside it, never one on the `PATH`.
The proxy and its directory must belong to `lexebot`'s user or root, and
nobody else may write them.
The service doesn't get `LEXEBOT_TINFOIL_PROXY`, so it runs the proxy beside
`lexebot`.
The proxy starts with an empty environment, so a machine that reaches the
internet only through an HTTP proxy can't use Tinfoil.
A `lexebot` built with Cargo has no proxy beside it, so build one to name:

```sh
nix build --impure --expr 'let lock = builtins.fromJSON (builtins.readFile ../lexe-cloud/flake.lock); in (import ../lexe-cloud/nix/pkgs { pkgs = import (builtins.fetchTree lock.nodes.nixpkgs.locked) { }; }).tinfoil-proxy'
export LEXEBOT_TINFOIL_PROXY=$PWD/result/bin/tinfoil-proxy
```

### Where its secrets rest

`lexebot login` keeps the keys the home needs and a home key of its own,
never the account's agent secret, seed or key.
On macOS they rest in the login keychain, in an item that trusts only the
`lexebot` that made it, so another program gets them only if you allow it in
a dialog that asks for your login password.
Releases are one program to the keychain, but any other build asks as it
starts, so allow only the dialog that a `lexebot` you just built or installed
raises.
On Linux they rest in files that only the user can read.
Either way, they yield to root, and to a program that can read `lexebot`'s
memory.
`lexebot` replaces its secrets, and the user's, with a marker in all it
stores, streams or sends to the model.

### The sandbox

On a machine, the agent works in `$HOME` as the user that runs `lexebot`, with
the user's files, network and tools.
Its commands run in a sandbox: Seatbelt on macOS, and bubblewrap on Linux.
Bubblewrap needs unprivileged user namespaces, which Ubuntu 23.10 and later
restrict with AppArmor, and Docker's default seccomp profile refuses.
`lexebot` runs only a `bwrap` the user can't replace, so none from a
single-user Nix store.
If the sandbox can't run, or doesn't hold when `lexebot run` probes it, it is
off: `lexebot status` says why, and every call that runs a program asks for
approval, whatever the mode.

A command in the sandbox can't:

- reach `lexebot`'s state directory, its socket, which answers approvals, or
  its memory, nor write its binary;
- gain rights through a set-user-ID program such as `sudo`;
- start a process outside the sandbox through the user's tmux servers on
  their default sockets, on macOS through launchd (`~/Library/LaunchAgents`
  too), `open` or Apple events, or on Linux through the user's service
  manager, session bus, `~/.config/systemd`, `environment.d` or `autostart`;
- on Linux, reach other processes through `/proc`, nor trace them.

The sandbox doesn't stop a command from:

- acting as the user, with the user's files, network and credentials;
- leaving code that the user's own programs run later: a shell's start-up
  files, git hooks, `.envrc`, or a `lexebot` earlier on the `PATH`, which
  would catch the password at the next login;
- using a server that runs commands for it: tmux on another socket, screen,
  Docker, or ssh once it adds a key to `~/.ssh/authorized_keys`;
- on Linux, typing into other windows on X11, or replacing a link that the
  service runs `lexebot` by;
- on macOS, making the keychain ask for the login password, to give it
  `lexebot`'s item. A released `lexebot` never asks that way, so deny it.

Nor does it stop root, the user's other accounts, or a debugger the user runs.

### Releases

A release is named by lexe.bot's version and the first 12 hex digits of its
commit, as `0.1.0-27347bf13d3d`; `lexebot --version` shows it, or that the
build is no release.
Lexe's CI signs a release for macOS with Lexe's Developer ID and hardened
runtime, under the identifier `bot.lexe.lexebot`.
`lexebot update` replaces a release that lexe.bot's installer installed with
a newer one, once it has checked the manifest's signature by a release key
built into `lexebot`, the download's size and SHA-256, and that it runs.
A machine home on a release downloads newer ones each day, and restarts into
one when a device asks.

### Without the backend

`lexebot/examples/fake-backend.rs` serves the tests' fake backend, and says
how to try `lexebot` against it.
The agent acts in `$HOME`, so on Linux give `lexebot run` a scratch one.

## License

Like the rest of this repository, it is under the PolyForm Noncommercial
License 1.0.0 (`../LICENSE.md`), unless a file says otherwise.
`agent/THIRD-PARTY.md` has the notices of the code taken from Pi.
`tinfoil-proxy` is Tinfoil's, under Apache-2.0, with Tinfoil's verifier built
in, under AGPL-3.0-or-later.
`lexebot` runs it as a program of its own, and never links it.
`tinfoil-proxy.LICENSE` holds the licences of the proxy and of each Go module
in it, and `tinfoil-proxy.SOURCE` names the commit it is built from.
