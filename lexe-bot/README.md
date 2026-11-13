# lexe.bot: the public part

lexe.bot is an AI agent with its own computer, where only its user can see
the data.
Its daemon, `botd`, runs on a lexe.cloud host or on the user's own machine,
and everything the user's devices and `botd` share is sealed under keys only
the user holds, and signed by whichever of them wrote it.
This workspace is the code that runs in those places, so that anyone can read
it and check what it does with their data.
The private side (control plane, web client, app, docs) is in
`../../lexe-bot/`; the build spec is `../../lexe-bot/doc/SPEC.md`.

- `core/`: `lexe-bot-core`, the types shared by `botd`, the clients and the
  control plane: ids, key derivation, signed and sealed records, the chat log
  and its model, the API's models and the agent session.
  No I/O; it builds for wasm32, so the web client runs the same code.
- `agent/`: `lexe-bot-agent`, the agent `botd` runs: the interfaces it
  drives an agent through (the harness that runs a turn, and the computer
  its tools act on), and their implementations:
  - `AgentHarness`, a loop of our own over an OpenAI-style chat completions
    endpoint, which runs each turn from the chat's path in the log alone;
  - the tools it calls (`read`, `shell`, `edit`, `write`, `search`, `list`),
    behind a `Tool` trait that `botd` implements for its own;
  - `LocalComputer`, this machine, and `RemoteComputer`, a client of the
    tool server (`serve`) that runs inside a cloud home's container.

  The tools' descriptions, schemas and output limits, and the system and
  summary prompts, are ported by hand from the Rust port of Pi in Maple's
  repository, at the revision `agent/THIRD-PARTY.md` names; nothing of it
  is a dependency. To follow upstream, diff `apps/maple-agent/crates/` from
  that revision to the new one, port what changed in the parts we took
  (`pi-coding-agent/src/tools/`, `system_prompt.rs`, `compaction.rs`), and
  update the revision.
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
