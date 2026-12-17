# lexe-bot-client: the clients' core

The web client and the app are UIs over this crate.
A UI sends the client the user's intents, and renders the view models in the
updates the client streams.
Keys, the log's replica, sync, the agent session and markdown parsing all live
here, so a UI holds no state of its own beyond what it last received.
The types a UI sees are plain data: `src/intent.rs`, `src/update.rs` and
`src/view.rs` define them, and their docs say what each intent does and what
each view holds. `../wasm/src/types.ts` declares them in TypeScript.

From lexe.bot's directory (`..`):

```sh
just cargo-doc                # the docs, into ../target/doc/, the fake's too
just ai-rust-ci               # check, format, docs and clippy, wasm32 too
just cargo-test               # the tests, this crate's among them
just wasm-test                # its tests built for wasm32, in Node
```

## On the web

`lexe-bot-wasm` (`../wasm/`) is this crate for browsers.

```sh
just wasm-build <dir>   # the module, its JS bindings and their types
just wasm-smoke         # drive the fake through a chat and a file in Node
```

The declarations use `Symbol.dispose`, so a `tsconfig.json` that checks them
needs `esnext` in its `lib`.

```ts
import init, { Client, type Update } from "./lexe_bot_wasm.js";

await init();
const client = Client.fake("signed_in"); // a `FakeScenario`
const subscription = client.subscribe((update: Update) => {
  // Apply it as `src/update.rs` says.
});
client.dispatch({ kind: "send", chat: null, text: "Hi", model: null });
subscription.close();
```

`Client.staging(deviceName)` and `Client.dev(backendUrl, cloudUrl,
deviceName)` make a client of real servers, and `../wasm/src/lib.rs`
documents each of the client's calls.

## In the app

With the `uniffi` feature, the types derive UniFFI's traits, so that the
app's bindings crate can generate Dart from them.
Natively, a client of the fake runs on a tokio runtime whose timer is
enabled:

```rust
let runtime = tokio::runtime::Handle::current();
let platform = Arc::new(NativePlatform::new(runtime));
let client = Client::fake(platform, Scenario::SignedIn, true);
let mut updates = client.subscribe(); // a `Stream` of `Update`s
client.dispatch(Intent::Send {
    chat: None,
    text: "Hi".to_owned(),
    model: None,
    attachments: Vec::new(),
});
```

A real client takes a `Config` and a platform from `NativePlatform::open`,
which keeps the client's database in a directory.

## The fake

With the `fake` feature, `Client::fake` serves an in-memory account and a
scripted agent, with no server, so that a UI can be built and shown.
Its homes write real log records, signed as a real home's are, which the
client reads as it would a real log, so the views are the real client's.
`src/fake.rs`'s docs say what the fake does and what its agent answers.
It starts as a scenario, by name, such as `sync_offline`, and
`fake::Scenario` (`FakeScenario` in TypeScript) lists them.
