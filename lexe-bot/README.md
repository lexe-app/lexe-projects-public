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
`just wasm-build <dir>` builds the module and its bindings into `<dir>`, and
`just wasm-smoke` drives the fake through a chat from Node.
