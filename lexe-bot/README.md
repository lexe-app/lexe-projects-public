# lexe.bot: the public part

lexe.bot is an AI agent with its own computer, where only its user can see
the data.
Its daemon, `botd`, runs on a lexe.cloud host or on the user's own machine,
and everything the user's devices and `botd` share is sealed under keys only
the user holds.
This workspace is the code that runs in those places, so that anyone can read
it and check what it does with their data.
The private side (control plane, web client, app, docs) is in
`../../lexe-bot/`; the build spec is `../../lexe-bot/doc/SPEC.md`.

- `core/`: `lexe-bot-core`, the types shared by `botd`, the clients and the
  control plane: ids, key derivation, sealed records, the chat log and its
  model, the API's models and the agent session.
  No I/O; it builds for wasm32, so the web client runs the same code.
- `agent/`: `lexe-bot-agent`, the interfaces `botd` drives an agent through:
  the harness that runs a turn, and the computer its tools act on.

The crates form their own Cargo workspace with their own lockfile, separate
from the private one at the repo root, and use lexe.cloud's
(`../lexe-cloud/`) by path.
`just lexe-bot public ai-rust-ci` from the repo root checks it, including
that `lexe-bot-core` builds for `wasm32-unknown-unknown`.
