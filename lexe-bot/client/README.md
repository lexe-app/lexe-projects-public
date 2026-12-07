# lexe-bot-client: the clients' core

The web client and the app are UIs over this crate.
A UI sends the client the user's intents, and renders the view models in the
updates the client streams.
Keys, the log's replica, sync, the agent session and markdown parsing all live
here, so a UI holds no state of its own beyond what it last received.

The types a UI sees are plain data, defined in `src/intent.rs`,
`src/update.rs`, `src/view.rs`, `src/files.rs` and `src/markdown.rs`.
In JSON, ids are lowercase hex strings, times are unix milliseconds, and an
enum with data is an object tagged by its `kind`.
`../wasm/src/types.ts` declares the same types in TypeScript.

## The web client

From `public/lexe-bot`, `just wasm-build <dir>` builds the module into `<dir>`
(relative to `public/lexe-bot`): `lexe_bot_wasm.js`, `lexe_bot_wasm_bg.wasm`,
and `lexe_bot_wasm.d.ts`, which includes every type in `types.ts`.
The declarations use `Symbol.dispose`, so a `tsconfig.json` that checks them
needs `esnext` in its `lib`.

```ts
import init, { Client, type Update } from "./lexe_bot_wasm.js";

await init();
const client = Client.fake("signed_in"); // a `FakeScenario`
const subscription = client.subscribe((update: Update) => {
  // Apply the update; see below.
});
client.dispatch({ kind: "send", chat: null, text: "Look at my notes" });
subscription.close();
```

`Client.staging(deviceName)` makes a client of staging's servers, at the
backend URL that staging's app takes too, and
`Client.dev(backendUrl, cloudUrl, deviceName)` one of a dev stack.
In a browser, the client keeps its replica and the device's identity in
IndexedDB, and the account's seed in memory only: after a reload, the account
is `locked` until the password unlocks it.
What the user does shows at once, and stays on the device, sealed, until the
server has it, so it survives a reload or a spell offline.
It is sent only once stored, and a store that fails is tried again until it
succeeds. `dispatch` returns at once, so storing follows a moment after: a
crash in that moment loses what was shown, a known limit.
A tab asked to let go of the account first stores what it hasn't.
The replica is a cache: a build that reads the log differently, newer or
older, drops it and reads the log again from the start, holding the server
to the old replica's last entry, and keeping what it hadn't sent.
It keeps the log's epoch: a sign-up names epoch 0, and a device that signs
in takes the epoch of its first read, writing nothing until then.

What the client reads off the network is capped by size before it is
buffered, with one exception a page can't avoid: a browser takes a whole
WebSocket message before the page can measure it, so on the web the cap on a
socket's messages is no bound on memory. An over-long one closes the socket,
but only once the browser holds all of it.
Messages wait for the client in a queue of 64, and a socket whose queue
overflows closes; catching up on the log goes through pages that the client
asks for at its own pace.

Unlocking reads the whole replica, and checks each record's signature: in a
browser that takes about 110 µs a record, or 11 s for 100,000, against about
45 µs natively, a known limit of v1 (`SPEC.md` section 12).
The client reads and applies the log in slices of about 10 ms, so the page
stays responsive meanwhile; `just wasm-bench` measures both.

`checkPassword(password, email)` gives the verdict that signing up would give
on a new password, an `ErrorView` or `null`, quickly enough to call on each
keystroke; natively it is `password::check_password`.
A credit is a tenth of a cent: 1,000 USD micro-dollars.
`creditWords(micro)` says a balance of USD micro-dollars as `credits` does:
whole credits, rounded toward less credit, so a balance never reads higher
than it is, a minus sign below zero, and "under 1 credit" for less than one
above zero; natively it is `credit::words`. The history's rows say a signed
amount, `+5,000 credits` or `−1 credit`, as `credit::signed_words` does: an
amount under a credit reads as 1, so a charge never reads lower than it is.
Dollars show only where money changes hands, and in the core's words too:
`dollarWords(cents)` says a price, `$25`, `$12.50` or `$1,000`
(`credit::dollars`), and `topUpCreditWords(cents)` the credit a top-up of
that many cents buys, `25,000 credits` (`credit::top_up_words`).
`qrCode(data)` gives the modules of a QR code for a link or an invoice,
`size` a side and whether each is `dark`, row by row from the top left, or
`null` past 2,953 bytes (`qr::encode`). It is at least 77 modules a side, by
the Lexe wallet's rule, so that short data draws at the scale of an
invoice's; it has no quiet zone, so the UI leaves a margin of 4 modules or
more around it.

Signed out, a page reached by a mailed link calls the client's reset
functions, each a promise that rejects with an `ErrorView`:
`askReset(email)` asks lexe.bot to mail a link that resets the account with
this address, and one that only stops its plan's renewal, and resolves the
same whether or not an account has it; `lookAtLink(token)` gives a
`LinkView`, what the link does, for which account, until when, and for a
renewal link the plan's `RenewalView`, without using it; `reset(token,
password)` makes the account anew under the password, as signing up does,
then the session shows its recovery code; and `stopRenewal(token)` stops the
plan's renewal and gives its `RenewalView`. A link that is unknown, expired
or used rejects with kind `link_gone`. The token is what follows `#` in the
link; the client sends it only in the body of a request, and never stores or
logs it. A reset that loses its answer can be asked again with the same
password, and ends signed in to the new account.
The app has `ask_reset` alone, so that a reset happens on the web.

The Files page moves and changes a home's files with calls of its own,
each a promise that rejects with an `ErrorView`. `readFileRange(home, path,
offset, len)` gives a `FileRangeView`: up to 1 MiB of the file from
`offset`, as a `Uint8Array` in `data`, and the file's whole `size` as it is
now, which a reader by ranges checks stays the same. `writeFile(home, path,
upload, offset, data, last, replace)` uploads a piece of at most 1 MiB:
`upload` is null for the first, for which the client draws the upload's id,
and the `FileWrittenView` it gives has that id and the bytes `taken` so far.
`cancelUpload(home, upload)` cancels one under way. `makeFolder(home, path)`,
`renameFile(home, from, to)`, which never replaces, and `removeFile(home,
path, recursive)` resolve once done. Paths are as for `list_files`. Each call
fails at once while the home's session isn't open or the home is too old to
take it, which `files.changes_files` says, and after 2 minutes unanswered.
The app has the same as async methods, which throw `CallError`.

A message carries files uploaded before it is sent, each a promise that
rejects with an `ErrorView`. `attach(name, mediaType, data)` seals a
file's bytes, a `Uint8Array`, into a blob under the log key and uploads
it, after this client's uploads before it, and gives the
`AttachmentView` that `send`'s `attachments` take. It rejects at once,
asking nothing of the server, with kind `too_large` for a file over
`maxAttachmentBytes()` (33,030,140 bytes, about 31.5 MiB), and with
`storage_full` past the account's storage, `network` when lexe.bot can't
be reached, or `other` while no account is unlocked. A file with no type
is `application/octet-stream`. `download(hash)` gives the bytes of the
file that an attachment's `hash` names. A message carries at most
`maxAttachments()` (10) files, and may be files with no text. The core
keeps none of a composer's files: the UI holds what it attached until it
sends, and gets them back from a rewind's `composer` or a refused send's
`unsent`. Sealing runs on the page's one thread: a file of 31.5 MiB holds
it for about 3 s, as `just wasm-smoke` measures in Node.
The app has `attach`, whose `Attached` holds the `AttachmentView`,
`download`, `max_attachment_bytes` and `max_attachments`; the calls throw
a `FailedCallException`.

`exportChat(chat)` gives a chat as a Markdown file, a `ChatExportView` of
its file's `name` and its `text`, made from what this device holds: it
needs no network, and the chat need not be open. It throws an `ErrorView`
for a chat the device doesn't hold, or while no account is unlocked. The
app's `export_chat` gives a `ChatExport` of the `name` and the text as
UTF-8 `data`, made off the UI's thread.

`dispatch` throws if its argument isn't an `Intent`.
`subscribe` calls back from the event loop, never during `dispatch`.
`just wasm-smoke` builds the module and drives the fake through a chat and
the largest file's upload and download from Node, with `../wasm/smoke.mjs`,
which is also an example of applying updates.
Node has no Web Locks, so it takes `Client.fakeForTests(scenario)`, whose
clients all get the account; elsewhere, a client without Web Locks shows
`failed`.

## The app

With the `fake` feature, a native client of the fake runs on a tokio runtime
whose timer is enabled:

```rust
let runtime = tokio::runtime::Handle::current();
let platform = Arc::new(NativePlatform::new(runtime));
let client = Client::fake(platform, Scenario::SignedIn);
let mut updates = client.subscribe(); // a `Stream` of `Update`s
client.dispatch(Intent::Send {
    chat: None,
    text: "Hi".to_owned(),
    model: None,
    attachments: Vec::new(),
});
```

A real client keeps its database in a directory, and its secrets in the OS
keychain through the app's `SecretStore`, or else in the database, which only
its user can read.
It keeps the account's seed there too, so the app opens unlocked.
A build that gains a store opens with `NativePlatform::open_moving_into`,
which clears the store of what an earlier install left, moves the database's
secrets into it and marks the database, or leaves them in the database if the
store fails.
A build without a store refuses a database so marked, rather than find no
secrets there and make the device a new identity.

```rust
let platform = NativePlatform::open(runtime, &data_dir, Some(keychain))?;
let client = Client::new(Config::staging("Phone".to_owned()), Arc::new(platform));
```

With the `uniffi` feature, every type that `Intent` and `Update` reach derives
UniFFI's traits, so that the app's bindings crate can generate Dart from them;
a type that crosses without them fails that build.

## Applying updates

Each update but `blocks` holds the whole new value of the view it names, so a
UI replaces its copy.
A new subscriber first gets one update of each view, which together give the
state as it is.

The open chat is a header (`chat`) and a list of keyed blocks (`blocks`).
A block's key stays the same for as long as the block is shown, even as a
streamed reply lands in the log.
A `blocks` update holds only the blocks that are new or changed, each whole.
If the order changed, it also holds every key in order, and a block whose key
is missing from them is removed.
A `chat` update that opens another chat means the old blocks are gone, and a
`blocks` update with every block follows.

## The fake

`Client::fake` serves an in-memory account and a scripted agent, with no
server.
Its homes write real log records, signed as a real home's are, which the
client reads with the same reducer as it will a real log, so the views are
those of the real client.

- Any account number and password sign in, except the password
  `wrong password`, which fails as a wrong password would.
  The same goes for unlocking, changing the password, setting or removing
  the email, and deleting the account, which otherwise signs out with "Your
  account was deleted."
- Signing up checks the password's strength, then shows a real recovery code
  for a new, empty account.
  Recovering takes any well-formed recovery code.
- Signing up with an email, or in with one once the password is right, mails
  the code `1234-5678` there, which the session then awaits; any other code
  is wrong. `resend_code` mails it again once, and is then refused with an
  error of kind `rate_limited`. `resume_code` takes up a step that then asks
  for the password, which any but `wrong password` is, or a sign-up's too
  weak. Setting the account's email mails it
  likewise, and removing it takes a moment.
- The account starts with three chats: a markdown reply, tool calls with an
  approval, and a report with an edited message, an email sent (an effect), and
  a failed turn.
- "Cloud" sleeps until a send, a focus or `wake`, then goes through each step
  of a wake.
- "Work laptop" is a machine home this device isn't paired with.
  It answers requests, but streams nothing until paired with the code
  `1234 5678`.
- The agent answers a message with reasoning, a markdown reply, a shell
  command and its output, and a call to write a file that waits for approval.
  The turn goes on once the call is answered, or once a message moves past
  it: the call then ends not approved, and the message gets a short reply.
- A message with "quick" in it gets a short reply, "long" a long one, "fail"
  a turn that fails, and "loop" a turn that runs a command over and over
  until it stops at its bound.
- `stop` stops a turn, including one waiting for an approval.
- A message with "remember" in it gets a call to `remember`, which keeps the
  message as a new line of its home's memory, unless the settings turn memory
  off. The cloud home's memory starts with a few lines its agent kept.
- Settings take effect at once, and a home writes each routine it is asked
  for, but runs none.
- One tab at a time has the account, as with the real client: a second
  shows `open_elsewhere` until `use_here`.
- It is the same each run: its homes' and chats' ids, and a new account's
  number and recovery code, so that its screens are too.
- An account that a sign-in, a sign-up, a recovery or an unlock opens has
  its credit read 250 ms later, as the real client reads it once an account
  opens: `credits` is null until then. A scenario that starts signed in
  starts with it read.
- The account has 12,345 credits, a plan paid by card that renews, with 40%
  of the week's allowance used, and a history of 156
  entries, three pages and more at 50 a page: a day's `compute` and `models`
  for each of 75 days, paid for by the allowance, the credit or both, a
  monthly `payment` for the plan, a `top_up` that first paid 1,234 credits
  owed, an `adjustment` with a note, and one of a kind this version doesn't
  know.
- `attach` seals a file and keeps it in memory at once, with no limit but
  the size, and `download` gives it back. A message's files go into its
  node, as a home writes them.
- Deleting a machine home takes a moment, then the home is gone. The cloud
  home can't be deleted.
- Only the cloud home of `home_halted` halts; each other refuses `start_over`.
- Only "Work laptop" of an `update_*` scenario has an update ready.
- Only the cloud home of a `disk_*` scenario says its disk.
- The cloud home's files are a tree in memory, which its calls change, and
  answer 250 ms later. `heatmap.svg` and `recording.wav` are larger than
  `read_file` reads, `server.log` too, which grows as each range of it is
  read, and the agent may not open `private`. A machine home has no files.
- A checkout or a top-up opens a page on `checkout.invalid`, which resolves
  to nothing, and stays `ready` until the page closes unpaid an hour later,
  unless a `checkout_*` scenario settles it. With the plan's card saved, a
  checkout fails as the server's would, and `open_portal` gives
  `https://portal.invalid/`. The connected wallet pays each charge at once,
  unless a `wallet_charge_*` scenario says otherwise, and paying the plan
  makes its renewal the wallet's. A top-up by invoice shows an invoice that
  no wallet pays, which expires unpaid 10 minutes later, unless an
  `invoice_*` scenario settles it.
- A flow that connects a wallet opens a link on `.invalid`, or a
  `nostr+walletauth` URI, and its wallet connects 3 s later, unless a
  `connect_*` scenario ends it otherwise; `wallet_returned` with any approval
  connects it too. A pasted `nostr+walletconnect` string connects, and any
  other fails as one that doesn't parse would. Disconnecting ends the
  wallet's renewal of the plan.
- `set_renewal` stops the plan's renewal, or resumes it by the card saved,
  else by a wallet that can pay, as the server does; with neither, and in
  `resume_refused`, a resume fails with an error of kind
  `nothing_to_resume`. Either way the plan is read again.
- Signed out, `ask_reset` answers at once. The mailed links' tokens are
  fixed: `reset` resets the account, which keeps its number, email, plan and
  credit, and shows a new recovery code with its email, `user@example.com`
  in `email_none`; `reset-fails` fails as the network would; `reset-lost`
  loses the first answer, and goes through when asked again. `renewal` stops
  a plan that renews, and `no-renewal` finds that nothing renews. Every
  other token is a dead link, of kind `link_gone`. A used link is dead too,
  until the client starts again, as a reloaded page does.
- A message with "choose" in it gets a reply and an `ask_user` call, "Which
  size?" of Small, Medium and Large, which shows as a `question`; a message
  that is just one of those sizes gets "Small it is.", or the size sent.
- A message with "picture" in it gets a `show_pictures` call of three
  made-up mugs, PNGs kept as blobs, the first linked, which shows as
  `pictures`, then a reply.
- A message with "mail" or "calendar" in it gets an `offer` card, which waits
  for the user, unless a `connected` connection of the home grants it
  already; a `broken` one grants nothing until connected again. "Cloud"
  connects Google and Microsoft, and "Work laptop" nothing, `unavailable`
  with "Only lexe.bot's cloud home connects mail and calendar for now". Each
  why is a home's own sentence, which has no final full stop. A flow opens a
  link on `.invalid` and connects 3 s later, as if the user came back from
  the provider, for `user@example.com` at Google or `user@outlook.com` at
  Microsoft, unless a `connection_*` scenario ends it otherwise; the offers
  waiting for what it grants go on. A `disconnect` is answered at once:
  Google's revoked, Microsoft's not. Deleting the account disconnects its
  connections first, and names those not revoked.
- "Cloud"'s computer holds `companies/acme/` with `brief.md` (headings, a
  table and a list), `open-questions.md` and `log.md`; `data.csv`;
  `logo.png`, which isn't UTF-8; `notes/summary.md`, as the agent writes
  it; `recording.wav`, too large to send; and `private/`, which the agent
  may not open. Each answer comes a moment
  after its request. "Work laptop" refuses, as a machine home does.

It starts as its scenario (`FakeScenario`, `fake::Scenario`) says, which it
takes by name, through the same reducers and views as the real client:

| Scenario | Starts |
|---|---|
| `signed_out` | signed out |
| `signed_in` | signed in, where a wallet's connection is approved 3 s after its flow opens |
| `invite_required` | signed out, where a `sign_up` without an invite ends `signed_out` with an `invite` error, and one with any invite goes on, its `awaiting_code` with `invite_months` 1 |
| `sign_up_unfinished` | signed out with `sign_up_unfinished`: a `sign_up` with any password but `wrong password` finishes it, and `discard_sign_up` forgets it |
| `code_sign_up` | `awaiting_code` that a `sign_up` mailed to `new@example.com` |
| `code_sign_in` | `awaiting_code` that a `sign_in` mailed to `user@example.com` |
| `code_wrong` | as `code_sign_in`, with a wrong code entered: an error of kind `bad_code` |
| `code_spent` | as `code_sign_in`, with the code expired: each `enter_code` ends with an error of kind `bad_code` until `resend_code` mails a new one |
| `email_taken` | as `code_sign_up`, where the address signs in to another account by the time its code is entered: `signed_out` with an error of kind `email`. A new email set in Settings is taken too: `email_change` `refused` |
| `sync_offline` | signed in, with `sync` `offline`: what the user writes stays pending |
| `sync_refused` | signed in, with `sync` `refused`: what the user writes stays pending |
| `cloud_start_failed` | signed in, with the cloud home `failed`, as each wake then fails: it waits for a new host, at step `booting`, which never starts |
| `cloud_no_host` | signed in, with the cloud home `failed`, as each wake then fails at once: "No host has room for the cloud home now. Try again in a few minutes." |
| `delete_fails` | signed in, where deleting a machine home ends `failed` |
| `delete_payment_pending` | signed in, where `delete_account` is `refused`, as a payment is under way |
| `deleted_elsewhere` | signed in, until the account is deleted elsewhere 3 s after it starts: `signed_out` with an error of kind `account_deleted`, "This account was deleted." |
| `reset_elsewhere` | signed in, until the account is reset elsewhere 3 s after it starts: `signed_out` with an error of kind `account_reset`, "This account was reset on <date>. Sign in with its new password." |
| `email_none` | signed in, with no email |
| `email_adding` | signed in with no email, its `email_change` `awaiting_code` for `new@example.com` |
| `email_changing` | signed in, its `email_change` `awaiting_code` for `new@example.com` |
| `email_refused` | signed in, where `set_email` is `refused` with an error of kind `rate_limited`, and `remove_email` with one of kind `network` |
| `email_undeliverable` | signed in, with `email_refused`, as the mail provider no longer sends to the email, until `confirm_email` sets a new one or `remove_email` removes it |
| `no_credit` | signed in, with the week's allowance used up and the credit below zero: each turn ends `no_credit`, and waking the cloud home fails with an error of kind `no_credit`. Its server takes cards alone, so `can.connect_wallet` is false |
| `credits_fail` | signed in, where the first read of each page of the credit history fails with a `network` error, and reading it again succeeds |
| `deposit_kept` | signed in, with the cloud home's key kept for unattended wakes |
| `deposit_earlier` | signed in, with the key kept and an earlier copy on a key host that can no longer be reached |
| `deposit_failed` | signed in, where this device's last try to keep the key failed, and each try fails, so the cloud home's routines wait for a device |
| `sandbox_in_force` | signed in, with "Work laptop" paired and its sandbox in force |
| `sandbox_off` | signed in, with "Work laptop" paired and its sandbox off, so `shell` and `search` ask every time |
| `sandbox_off_waiting` | as `sandbox_off`, with a chat on "Work laptop", "This week's notes", waiting at a `shell` call that asks first only for that, though `auto` runs commands unasked: its approval's `why` says so |
| `update_ready` | signed in, with "Work laptop" paired and its `update` ready, `0.1.1-8f3c2a91d5e7`. An `update_lexebot` shows it `restarting` for 250 ms, then the home `connecting` with no `update` for 250 ms, as it restarts, then `online` on the new release, with none |
| `update_refused` | as `update_ready`, where an `update_lexebot` shows it `restarting` for 250 ms, then fails with an error of kind `other`, "Failed to switch to lexebot 0.1.1-8f3c2a91d5e7: Another update of lexebot runs", as `lexebot` says it while another update runs; the `update` stays |
| `plan_none` | signed in, with no plan, so that nothing can be spent, credit or not. A `sign_up` makes an account without one too, as on the server |
| `plan_used_up` | signed in, with the week's allowance used up, 1,234 credits owed past it, and no credit |
| `plan_lapsed` | signed in, with the plan lapsed and two months owed |
| `plan_cancelled` | signed in, with the plan paid by card and cancelled: it doesn't renew |
| `plan_comped` | signed in, with the plan given by Lexe and no card saved |
| `resume_refused` | as `plan_cancelled`, where resuming the renewal fails with an error of kind `nothing_to_resume`, as the card was removed elsewhere: the plan read again then shows no `renewal` |
| `checkout_paid` | signed in, with no plan, where each checkout or top-up is paid 3 s after its page opens |
| `checkout_fails` | signed in, with no plan, where each checkout or top-up fails 3 s after its page opens |
| `checkout_expires` | signed in, with no plan, where each checkout's or top-up's page closes unpaid 3 s after it opens |
| `routine_waits` | signed in, with a routine whose run on the cloud home stopped an hour ago at its first action, for an approval nobody gave, and the cloud home asleep since |
| `routine_missed` | signed in, with unattended wakes off, and two routines on the cloud home that never ran, though each was to run once, an hour or two ago: one on, whose runs go ahead without asking (`auto`), and one off. Turning unattended wakes on wakes the cloud home, which runs the one on. The fake's cloud home runs no other routine but one that runs once and whose time passed |
| `computer_deleted` | signed in, with the plan broken and the cloud home's computer deleted three days ago: `no_computer`, `with_plan` |
| `computer_deleted_active` | signed in, with the cloud home's computer deleted two days ago: `no_computer`, `when_used`. A wake of the user's makes it a new one, then wakes it, and its chats go on; a routine's makes none |
| `computer_new` | signed in, with the cloud home on a new computer, the one before deleted ten days ago: `files_gone_before` |
| `wallet_connected` | signed in, with a Lexe wallet connected, which paid the last month and renews the plan: `ready` |
| `wallet_retrying` | signed in, with the plan's months ended three hours ago and its renewal by the wallet failed: `retrying`, in five hours |
| `wallet_revoked` | signed in, with the wallet's connection revoked, so that it renews nothing: `revoked` |
| `wallet_expired` | signed in, with an NWC wallet whose connection expired yesterday, which still renews the plan: `expired` |
| `connect_rejected` | signed in, where each wallet refuses its connection 3 s after its flow opens: `rejected`, with why |
| `connect_expires` | signed in, where nobody approves a wallet's connection: `expired` 3 s after its flow opens |
| `wallet_charge_slow` | signed in, with no plan and a Lexe wallet connected, which pays each charge 3 s after it is asked: `charging`, then `paid` |
| `wallet_charge_fails` | signed in, with no plan and a Lexe wallet connected, which refuses each charge 3 s after it is asked: `charging`, then `failed` with the wallet's words |
| `invoice_paid` | signed in, where each invoice is paid 3 s after it shows |
| `invoice_expires` | signed in, where each invoice expires unpaid 3 s after it shows |
| `connections_none` | signed in, with the cloud home awake and nothing connected to it: its `connect.can` offers Google and Microsoft |
| `mail_connected` | signed in, with the cloud home awake and the user's mail at Google connected to it |
| `send_auto` | as `mail_connected`, in `auto` mode with `send` `auto`, so mail and invites go out without asking, and a chat on the cloud home, "Running late", where the agent sent a mail unasked: its call, with no approval, its result, and the effect "Sent a mail" |
| `connection_broken` | signed in, with the cloud home awake and the user's mail and calendar at Google connected to it, `broken` with "Google refused the grant: connect the account again": an offer of either waits, and connecting Google again repairs it |
| `connection_flow_open` | signed in, with the cloud home awake and a flow open on it that connects the user's mail at Google, which nobody finishes |
| `connections_unavailable` | signed in, with the cloud home awake and its connections `unavailable` with "This home's connections don't open", as its vault doesn't open: `connect` fails at once |
| `offer_waiting` | signed in, with the cloud home awake and a chat on it, "Acme's invoice", waiting at the agent's offer to connect the user's mail |
| `connection_fails` | signed in, with the cloud home awake, where each flow that connects mail or calendar `failed` 3 s after it opens with "You said no at Google, so nothing was connected", or at Microsoft for a Microsoft flow |
| `connection_expires` | signed in, with the cloud home awake, where nobody finishes a flow that connects mail or calendar: `expired` 3 s after it opens |
| `home_halted` | signed in, with the cloud home awake and `halted`, as it refused the server's log for being shorter than what it last read, and a chat on it, "Packing", holding a request sent before the halt: its run `halted`. A `start_over` shows the cloud home `connecting` for 250 ms, then `online`, and the request runs; then it refuses another, as a home that hasn't halted does in every scenario |
| `home_unreachable` | signed in, with the cloud home awake and `unreachable`, with lexe.bot's words for the sockets the account has open, as each try at its session is refused: it never connects, and a wake does nothing |
| `disk_third_used` | signed in, with the cloud home awake and its `disk` a third used: "13 GB of 40 GB used", no `warning` |
| `disk_almost_full` | signed in, with the cloud home awake and its `disk` almost full: "37 GB of 40 GB used", past 90 %, with its `warning` |
| `model_quiet` | signed in, with the cloud home awake, where the model of each turn says nothing for 25 s, then answers as usual: its chat shows `model_quiet` from 20 s in until the answer streams |

In every scenario a turn ends `no_credit`, and a wake is refused, while the
account can spend nothing, as on the server; a new account's plan never ends,
as on a dev server, except in `plan_none`.

## Intents

A password, a recovery code, a mailed code, a pairing code and a pasted
connection string are each a `Secret`, as are the code that `recovery_code`
shows and the link of a flow that connects a wallet, or mail or calendar,
which whoever opens it could use in the user's place: a string in JSON and
in the bindings, whose `Debug` shows nothing of it. The core keeps a link in
memory alone, and reads a secret only where it must: the password's stretch,
the code's parse, the pairing, and the request that connects a pasted wallet.

| `kind` | Fields | What comes of it |
|---|---|---|
| `sign_up` | password, email or null, invite | `session`: working, then `recovery_code`; with an email, `awaiting_code` first |
| `discard_sign_up` | | `session`: `signed_out` with no unfinished sign-up |
| `use_here` | | from `open_elsewhere`: the other tab or window locks and lets go, and this one starts |
| `reset_device` | | from `failed` as `unreadable`: everything the device keeps forgotten, then `signed_out`, or still `failed` with why the reset failed |
| `sign_in` | name: an email or an account number, as typed; password | `session`: working, then `ready`; by email, `awaiting_code` first |
| `enter_code` | code; password, or null but where `password_needed` asks for it | from `awaiting_code`: working, then as its task goes on, or `awaiting_code` with an error of kind `bad_code`; where the password was asked for, one refused shows as of kind `password` or `bad_login`, still asked for |
| `resend_code` | password, or null but for a sign-in where `password_needed` asks for it | from `awaiting_code`: another code mailed in the same flow, so that one mailed before still works, a later `mailed_at`, and the error cleared |
| `resume_code` | task, flow, email, mail_kept, invite, invite_months, mailed_at, as `awaiting_code` showed them | from `signed_out`: `awaiting_code` again, `password_needed`, as after a reload that lost the step |
| `cancel_code` | | from `awaiting_code`: `signed_out` |
| `recover` | code, password | as for `sign_in` by number |
| `recovery_code_saved` | | `session`: `ready` |
| `unlock` | password | `session`: `ready`, or `locked` with an error |
| `lock`, `sign_out` | | `session`: `locked`, or working on `sign_out`, then `signed_out` |
| `change_password` | current, password | `ready`'s `changing_password`, then `password_changed` |
| `delete_account` | password | `ready`'s `deletion`: `stretching`, then `disconnecting` while the homes disconnect the account's connections, then `deleting`; then `session`: `signed_out`, or `deletion`: `refused` with an error. Nothing while one is under way |
| `dismiss_account_deletion` | | a `refused` `deletion`: null |
| `set_email` | email | `ready`'s `email_change`: `sending`, then `awaiting_code`, or `refused` with an error. Nothing while one is under way |
| `confirm_email` | code, password | from `awaiting_code`: `confirming`, then `email` set, `email_refused` false and `email_change` null, or `awaiting_code` with an error of kind `bad_code` or `bad_login`, or `refused` |
| `resend_email_code` | | from `awaiting_code`: another code mailed in the same flow, as for `resend_code`, and the error cleared |
| `cancel_email_change` | | an `awaiting_code` or `refused` `email_change`: null |
| `remove_email` | password | with an email: `email_change` `removing`, then `email` null, `email_refused` false and `email_change` null, or `refused`, as with an error of kind `bad_login` |
| `open_chat` | chat, or null | `chat`, then all of `blocks` |
| `send` | chat, or null for a new one, text, a new chat's model or null, and `attachments`, at most 10, each an `AttachmentView` that `attach` gave, or that a block or `composer` shows; none if left out | a `pending_send` block, then a `user` block; wakes the chat's cloud home as `focus` does. More than 10 files fail it, giving them back with the text in `unsent` |
| `stop` | chat | a `turn_end` block |
| `rewind` | chat, node of a `user` block | `composer` with its text and files, then `blocks`; wakes the chat's cloud home as `focus` does |
| `edit` | chat, node of a `user` block, text | a new branch, with the message's files; wakes the chat's cloud home as `focus` does |
| `regenerate` | chat, node | a new branch; wakes the chat's cloud home as `focus` does |
| `show_branch` | chat, node from `branches` | the other branch's `blocks`; wakes the chat's cloud home as `focus` does |
| `fork` | chat, node or null | a new chat, which opens; wakes the chat's cloud home as `focus` does |
| `rename`, `set_model` | chat, title or model | `chats`, `chat`; wakes the chat's cloud home as `focus` does |
| `delete` | chat | `chats` |
| `approve` | chat, call, allow | the `approval` block: asked, answering, answered; wakes the chat's cloud home as `focus` does, which takes the answer once up |
| `search` | query | `search`: the chats the list shows that hold every word of it, found on this device, by its first 256 characters and of those 16 words; a query with no words ends the search and forgets it |
| `focus`, `typing`, `tap` | chat, or null | hints: `focus` wakes the cloud home, and `typing`, at each keystroke that changes the composer's text, and `tap`, at each click or tap in the composer, wake it again if it is known to be asleep; the first `typing` after each `focus`, `send` or such a wake warms the model's cache |
| `select_home` | home | `homes`: where a new chat goes |
| `wake` | home | `homes`: the cloud home's wake steps |
| `start_over` | home | `homes`: the halted home `connecting` until it is up again, having read the log anew. It goes once the home's session is open, which a cloud home asleep wakes for as `focus` does, but makes no computer, and is dropped if the home shows asleep, offline or failed first. A home that hasn't halted refuses it, which shows nothing: the home shows as its next status says, as it does 60 s after a start over that it neither refuses nor acts on |
| `update_lexebot` | machine home | `homes`: its `update` `restarting`; as the home restarts into that release, its session closes, which takes the update with it. A home that fails to switch refuses it, with an `error` of kind `other` in its words, and the update stays, no longer restarting, unless its next status names none. With no `update` shown, an `error` at once, "No update is ready"; while restarting, nothing |
| `pair` | home, code | `homes`: the machine home's pairing |
| `delete_home` | machine home, its name as typed | `homes`: its `deletion` asked, working, then the home gone, or failed |
| `set_settings` | model or null, mode, `send` (`ask` or `auto`), unattended, memory | `settings`; a UI asks before it turns `send` on, in the words of `settings.send.confirm`, and asks nothing to turn it off; turning `unattended` on wakes, as `focus` does, each cloud home with a routine on, which leaves no alarm while it is off |
| `set_memory` | home, text: the whole memory, empty to clear it | the home's `memory`, at once, as this device's; it wakes nothing, and holds for the home's next new chat. Over `memory.max_len` bytes, an `error`, "Too long: 8,001 of 8,000 bytes", and nothing written |
| `save_routine` | id or null for a new one, home, schedule, prompt, chat or null, enabled, `auto`: whether its runs go ahead without asking, whatever the approval mode | `routines`: pending, then written by its home; while unattended wakes are on, one that is on wakes its cloud home as `focus` does, so that it leaves its alarm |
| `delete_routine` | id | `routines` |
| `connect` | home, provider (`google` or `microsoft`, of the home's `connect.can`), grants (`mail`, `calendar` or both) | the home's `connect.flow`: `starting`, then `open` with the provider's sign-in page as `link`, which the UI opens in the device's browser, then `connected`, `failed` with why, or `expired`; in the place of the flow there, which stops. A cloud home asleep wakes for it, and is sent it once up. Fails at once while the home's connections are `unavailable`, or for a provider it doesn't offer |
| `dismiss_connection` | home | the home's `connect.flow` null, and the flow, if it runs, stopped |
| `disconnect` | home, connection | the home's connection `disconnected`, `revoked` or not, once the home revoked and forgot its token; wakes a cloud home as `focus` does |
| `list_files` | home, path: relative to the agent's working directory, `""` for it, or absolute | the home's `files.folder`: `loading`, then `listed` with its entries, folders first, and whether it holds `more`, or `failed` with why. It goes to the home once its session is open, and wakes nothing; a home that doesn't answer within 45 s fails it |
| `read_file` | home, path, as for `list_files` | the home's `files.file`: `loading`, then `text` (with `markdown` for a `.md` or `.markdown` name), `binary`, `too_large` or `failed`; `data` is the bytes, base64 in JSON |
| `close_file` | home | the home's `files.file` null |
| `open_credits` | | `credit_history`: loading, then its first page |
| `more_credits` | | `credit_history`: its next page, if `more` |
| `refresh_credits` | | `credit_history`: its first page again |
| `plan_checkout` | method, one of `can.plan_by` | `credits.payment`: `starting`, then by card `ready` with Stripe's page, by wallet `charging` while the wallet takes a while, then `paid`, `failed` or `expired`; by wallet with no answer, `unconfirmed`; or `failed` at once, with nothing sent, by a method not in `can.plan_by` |
| `top_up` | cents, method, one of `can.top_up_by` | as for `plan_checkout`, and by invoice `invoice` with the invoice to pay, then `paid` or `expired`; or `failed` at once, with nothing sent, unless by a method in `can.top_up_by` and within the offer's range, or with the server's words for its limit on unpaid invoices |
| `open_portal` | | `credits.portal`: `starting`, then `ready` with Stripe's page, or `failed` |
| `set_renewal` | renews | the plan's `renewal` as lexe.bot then reads, or an error; resuming one that neither a card nor the connected wallet can renew fails with kind `nothing_to_resume`, for which the way is a checkout |
| `check_payment` | | the payment read at once, as when back from its page; an `unconfirmed` one asked again, as it was; with none `ready`, `charging` or `invoice`, the account |
| `dismiss_payment` | | `credits.payment` and `credits.portal` cleared, and the payment no longer read; but an `unconfirmed` payment stays, with `cant_check`, until a read of the credit since it was last asked |
| `connect_lexe` | | `credits.connect`: `starting`, then `open` with the LexeConnect link to open or show as a QR code, then `connected`, `rejected` or `expired`, or `failed` |
| `connect_nwc` | wallet: `alby`, `coinos` or `alby_go`, the wallets that approve by its link (see `NwcWallet`) | as for `connect_lexe`, its link Alby Hub's or Coinos's page, which returns to `/connect/nwc/return`, or else a `nostr+walletauth` URI, which Alby Go opens |
| `paste_wallet` | uri, the `nostr+walletconnect` string a wallet made, as Zeus, Primal and others do, and its wallet or null | `credits.connect`: `starting`, then `connected` or `failed` with the server's words; the string goes to the server, and stays nowhere on the device |
| `wallet_returned` | query, the return page's query string | `credits.connect`: `completing`, then as for `connect_nwc`; the flow it names needn't be the one shown |
| `dismiss_connect` | | `credits.connect` cleared, and the flow no longer read |
| `disconnect_wallet` | | `credits.wallet` null once the server deleted it, or an error |

A UI sends `focus` when the composer gains focus, and `typing` on the first
keystroke after that and on the first after each send; the core ignores any
more.

An intent that names an unknown chat, node, home or routine gives an `error`
update.
While a home is `halted`, `connect` on it, and each intent that would write
a request to it but `disconnect`, give an `error` update in its `halt`'s
words, the `title` then the `body`, and write nothing. `stop`, `focus`,
`typing`, `open_chat` and its files still go to it.
Where the server asks for an invite, `sign_up` without a good one ends
`signed_out` with an error of kind `invite`.
A request of the user's to a cloud home wakes it, as none takes effect
until the home has answered, and makes it a computer if it has none. A
disconnect wakes it too, and a routine does while it is on and unattended
wakes are, but neither makes a computer.
Focus, a request or a routine wakes a cloud home only once a read of the
credit found the account may spend, as the server refuses a wake otherwise.
Before the first read, and while it may spend nothing, each reads the credit
again instead, at most once every 10 s, and wakes the home if the read finds
it may. `wake` asks all the same.
A wake refused for want of credit leaves the cloud home `failed` with an
error of kind `no_credit`, which paying mends, not trying again. Nothing but
`wake` asks again until a read finds the account may spend more, and the
home then shows `asleep` again.
A cloud home whose computer goes to sleep before the home connects, as a
hold sleeps it, shows `asleep`, not `failed`, and its wake ends there. A
wake asked meanwhile then runs as one of its own.
A read that finds the account may spend, where the read before found it
couldn't, as once a plan is paid, wakes the home that focus wakes, the open
chat's or where a new chat goes, and each cloud home that a turn or an
answer of the user's waits on, as a send made meanwhile does. So does a read
that ends a refusal that failed such a home. If the read before was this
session's, not the kept credit, the read also wakes a cloud home, whatever
focus is on: the one focus wakes if it is one, else the first not retired.
The error, and a turn that ended `no_credit`, say why in words, as the
account stands at each render: `credits.why_out`.
A sign-up whose answer was lost may have gone through: `signed_out`'s
`sign_up_unfinished` says so, and the next `sign_up` with the same password
finishes it, whatever else it says, while another password fails.
The device forgets it only when the server refused it for good, for a bad
invite or as malformed, or on `discard_sign_up`; after any other error, the
account may yet be made from it.
`sign_out` shows `signed_out` only once the device holds nothing of the
account, with an error if clearing it failed; another `sign_out` tries again.
Meanwhile the session is `working` on `sign_out`, at step `clearing`, so
nothing can be sent.
`delete_account` deletes the account for good, and the device keeps all of
it until lexe.bot has. A wrong password (`bad_login`), a payment under way, a
rate limit or no answer leaves the account `ready`, its `deletion` `refused`
saying why. Asking again after no answer is safe, as an account already
deleted counts as done. Before that, once lexe.bot takes the password, each
home is asked to disconnect each of its connections not yet disconnected,
the cloud home woken if need be, for up to a minute: `disconnecting`. Once it
is deleted, the device forgets it as `sign_out` does, and shows `signed_out`
with an error of kind `account_deleted`, "Your account was deleted.", which
then names each connection not revoked, as its home said or for want of an
answer, with where to take lexe.bot's access away at its provider.
An account deleted elsewhere is forgotten in the same way. Once deleted,
lexe.bot refuses all of its requests, `/auth` included, and closes its
sockets, and the first refusal that reaches the device ends the session. It
then shows `signed_out` with an error of kind `account_deleted`, "This
account was deleted.", which is a notice rather than a failure. A locked
device learns it at its next `unlock`. Signing in to the account then fails
as for a wrong password, and `recover` says that it was deleted.
An account reset elsewhere is forgotten in the same way, but only by a
device that still keeps the account its session opened, so that a session
of the new account is never cleared. It then shows `signed_out` with an
error of kind `account_reset`, "This account was reset on <date>. Sign in
with its new password." Its old recovery code then ends `signed_out` with
an error of kind `recovery_code`, "This account was reset on <date>. This
recovery code no longer opens it.", and clears nothing.
`recover` takes the recovery code alone: the code is the seed, whose account
key proves the account, and lexe.bot then tells its number. A code that
matches no account ends `signed_out` with an error of kind `recovery_code`.
An email that isn't an address fails on the device, before any request:
`sign_up` and `sign_in` end `signed_out` with an error of kind `email` and
`account_number`, and `set_email` ends `refused`. lexe.bot's check is
stricter, and an address it refuses ends the same way, with its message. The
client sends an email as typed, trimmed, and lexe.bot normalizes it.
A sign-up or a sign-in by email awaits the code that lexe.bot mails, the
latter only once lexe.bot takes the password. What the password stretched
into is held in memory alone until the code is entered, or `cancel_code`, a
sign-out, a lock or another sign-up, sign-in or recovery drops it.
A wrong code, or one whose flow ended, awaits another, with an error of kind
`bad_code`; `resend_code` mails a new one. It clears the error at once, so
that its refusal shows anew, even one the same as the last. An address that
another account took meanwhile ends a sign-up `signed_out`, and a change of
the email `refused`, with an error of kind `email`. A sign-in whose password
lexe.bot no longer takes ends `signed_out`, kind `bad_login`. A refused
sign-in says "Wrong email or password" by email, and "Wrong account number or
password" by number.
Any other refusal of a sign-up by email ends `signed_out` as a sign-up's
refusal does; the form, sent again, mails a new code. Its invite is checked
before each code is mailed, by `resend_code` too, and again once the code is
entered. Each check says how many months of the plan the invite comps,
which `awaiting_code` shows as `invite_months`: 0 for none.
A sign-up whose answer was lost after it went through finishes with its
password and no code, as lexe.bot answers for the account key first.
The account's `email` follows lexe.bot's, which each read of the account
gives, and which the device keeps once it changes it.
Every intent waits until the session has left `starting`, then runs.
One client at a time has the account on a device, a tab or a window, so that
no two write as the same device: another shows `open_elsewhere`, and does
nothing until `use_here`, which on the web asks the one that has it to lock
and let go. Natively, where processes can't ask, it only tries again.
A client that let go, as a dropped one does, keeps nothing more on the
device.
A client that can't read what the device keeps, a browser without Web Locks,
which can't keep the account to one tab, or a native client that failed on a
bug shows `failed`, with the error, and ignores every intent; restarting it,
or reloading the page, tries again.
What the device keeps carries its layout's version. A store of a newer
build's layout fails as unreadable, and is left as it is.
Where what the device keeps can't be read, `failed` is `unreadable`, and
`reset_device` forgets it all and signs out, the one intent it takes. The
UI's words for it: title "This device's copy of lexe.bot can't be read",
body "Resetting forgets the account on this device. Your chats are safe on
lexe.bot: sign in again to get them back.", button "Reset this device".
On the web, a page that opens storage while a tab of an older build holds it
open shows `failed`, saying so, until that tab lets go, then starts by
itself; a page whose storage a newer build's tab opens stops, `failed`,
asking for a reload.
A cloud home whose host isn't ready by its wake's answer, or, if the
answer says nothing of the host, 10 s after the wake was asked for, waits
for lexe.cloud to boot one: from that answer or read until the host is
ready, it shows `waking` at step `booting`, which counts as the first step,
`placing`.
A computer asleep again after its wake woke it, with lexe.cloud's reason
for giving up on the wake, `wake_failure`, fails the wake in its words:
"No host has room for the cloud home now. Try again in a few minutes." for
`no_capacity`, and "The cloud home's new host failed to start. Try again."
for `host_failed` or a reason this version doesn't know. lexe.cloud clears
the reason as a wake places the computer, so a wake that found it going to
sleep, which placed nothing, ignores one. With no reason, as from an older
lexe.cloud, a computer that goes to sleep while its host boots fails the wake
alike, as lexe.cloud gave up on the host, unless the credit, read then, says
the account can spend nothing. Any other sleep or deletion during a wake
leaves the home `asleep`.
A cloud home this client woke stays `waking` at step `starting` until its
session opens, for up to a minute after the wake or the provisioning, while
its `lexebot` starts; past that, it shows `failed`, as does a wake that failed,
with why, until another wake or its session opens.
A wake that fails for a reason that may pass (lexe.bot or lexe.cloud failed,
lexe.cloud was out of reach, or a host was busy, with 503 `AtCapacity`) is
tried again after about 2, 4, 8, 15, 30, 30 and 30 s, jittered, but no later
than 2 minutes after its first try, and shows `waking` all the while: only its
last failure shows `failed`. A refusal, such as for want of credit, or of a
host with room (lexe.bot's 503 `NoHostCapacity`, in the words above, or the
relay's `NoFreeSlot`), shows at once. The tries stop once the home is up, and
a wake asked for meanwhile tries at once.
Not reaching lexe.bot fails no home, as `sync` says it: a session that can't
leaves its home as it was while it tries again, as `connecting` once an open
session closed, and a wake that can't, or whose tries find the sync offline,
leaves the home `asleep`, as it was before.
A session that lexe.bot refuses, or that breaks, shows the home `unreachable`
with why, and is tried again with a backoff. The home shows it through each
try, with the latest failure's words, until the session opens or finds it
asleep or offline: only a try with no failure behind it shows `connecting`.
A home whose session's status says it halted, having found the server's log
other than it read or past one of its limits, shows `halted` in place of
`online`, with `halt` in the core's words: a `title`, a `body` that gives the
home's words for why, then what starting over does, the `action` that starts
it over, and the `confirm` a UI asks first. A request sent before it halted
waits, and its chat's `run` shows `halted`. The device forgets a halt as the
session ends, which shows the home `connecting`, never `online`, so a cloud
home asleep shows `asleep`, halted or not, until it wakes.
Once `sync` is `live` again, the homes are read at once, and each cloud home
that a send or an approval waits on, unless listed connected, is woken as
`focus` would; one nobody waits on stays `asleep`.
Waking it follows its tenant on its host until its disk is open, then marks
the disk as seen on this device. A blank disk where this device saw one open
is refused as the home's missing; otherwise the host may format it. A tenant
that fails shows `failed`, with its host's words.
A wake whose tenant the relay says was provisioned already, by an earlier
wake or another device's, and hasn't failed, provisions nothing, and leaves
the home to start as above.
A cloud home whose computer was deleted is made a new one, at step `placing`,
by a wake of the user's: `wake`, `focus`, or a request other than a
disconnect or a routine. A disconnect, turning `unattended` on and saving a
routine wake no such home. The new computer's disk is one no device saw open,
so its host formats it, and the key is left again for it.
A make refused for want of credit is a wake refused for it, and one that
lexe.cloud failed is a failed wake. One that another device's is under way
for waits it out a few seconds, then fails the wake, saying so.
Only the server marks a payment paid, so while its page is `ready`, the
client reads it every 10 s, and on `check_payment` at once, though no sooner
than 3 s after the last read, as the server's limit on the payment routes
needs: 20 a minute an account, from all its devices. Once the limit refuses a
read, the next waits a minute, and the payment stays `ready`. Paid, the
account is read again, and the history's first page if it is open. A payment
the server still has pending 5 minutes after its page closed shows
`expired`. A payment is this device's alone, until it locks, signs out or
restarts; the server then answers the next `plan_checkout` with the payment
still pending. `plan_checkout` and `top_up` do nothing while a payment is
under way: `starting`, `ready`, `charging`, `unconfirmed` or `invoice`. A
checkout refused because a card already renews the plan fails, saying to
manage it, with `can.plan` `manage`.

A charge of the connected wallet is answered within about 20 s, paid, failed
or still `charging`, which is read every 10 s, and every minute once it has
taken 2 minutes. A payment refused because another is under way, which the
server names, shows that one as `charging`, and follows it. A charge whose
answer never comes may have gone through, so it is asked again as it was 2 s
and 8 s later, which the server charges once: a top-up by its idempotency
key, a new one for each `top_up`, and the plan by its one pending payment.
With no answer still, it shows `unconfirmed`, which `check_payment` asks
again. Until an answer, the device keeps the top-up and its key (under
`wallet-top-up`) with its account, so that it shows `unconfirmed` again
after a restart; one kept for another account is dropped unshown.
Dismissed once a read of the credit since it was last asked shows whether
it went through, a top-up is forgotten.

An invoice for a top-up is read as a page is. It shows `expired` once it
expires, by this device's clock, but is read on through the 5 minutes after,
so that one the server says was paid in time still shows `paid`. A top-up by
invoice for as much as an unpaid one with 2 minutes left gets that one again;
the server refuses another while 3 are unpaid.

A flow that connects a wallet is read every 3 s while `open` or
`completing`, until the server says it ended, or a minute past its
`expires_at`, 10 minutes after it opened, when it shows `expired`. A failed
read changes nothing, and one the server no longer has fails. The device
follows one flow at a time: a new one, or `dismiss_connect`, stops the reads
of the one before, but a wallet approved in it later still connects,
replacing the one connected. Only the server's word connects a wallet:
`connected` comes with the account read again.

## Updates

| `kind` | Holds |
|---|---|
| `session` | `starting`, `signed_out` (an error: why the last attempt failed, or with kind `account_deleted` or `account_reset` that the account was deleted or reset), `working` (task, step, and the task's steps in order), `awaiting_code` (task, `sign_up` or `sign_in`, the email it was mailed to, and an error, as of kind `bad_code`), `recovery_code` (code, account number, and email or null), `ready` (account, with its email, `email_refused` while the mail provider no longer sends to it, sync, `deletion` and `email_change`), `locked`, `open_elsewhere`, `failed` (an error, and `unreadable` where what the device keeps can't be read, so that `reset_device` is the way out) |
| `chats` | every chat, newest first: title, when it changed, `run`, as `chat` has it, and pending |
| `chat` | the open chat: title, model, what the agent is doing (`run`: `waiting_approval` while its turn waits for the user at a gated call, its home awake or not, and `halted` while a turn waits for a home that halted), `model_quiet` while the run is `thinking` and its home has said nothing of the chat for 20 s, since the run began to think, the chat opened, or its last delta, pending; or null |
| `blocks` | the open chat's new or changed blocks, and every key if the order changed |
| `homes` | each home: kind, name, selected, and asleep, waking, offline, connecting, `unreachable` with an error, unpaired, online with its computer, `halted` with its `halt`, or failed; for a cloud home whose computer was deleted, `no_computer` in place of asleep, with `deleted_at` and `next`: `with_plan` while the plan isn't active, and else `when_used`, by the plan, not by what is left to spend; and once it has a new computer, `files_gone_before`, when the one before was deleted, or null. Times are unix seconds. For a cloud home, `disk` once it measured it: `label` ("Disk"), `usage` ("12 GB of 40 GB used"), `used` and `total` in words, as the web's Files page says a size, and in bytes, `used_bytes` and `total_bytes`, the `fraction` used, for a bar, and a `warning`, `title` and `body`, from 90 % used or under 1 GiB free, or null. It is the last this device heard, through sleep and offline, until the home starts over or gets a new computer, none while it has none, and not kept across a restart. For a machine home, `deletion`: what deleting it does, in words, and how far a deletion is, and `sandbox` once its `lexebot` says: `in_force`, or `off` with `why` and the tools that then ask every time, `asks`, and `update` while its session is open and its last status names a newer release of `lexebot` ready to restart into, whatever the home's state: `release`, its name, as `lexebot --version` says it, and `restarting`, from `update_lexebot` until the home refuses or its session closes; null otherwise. Its `connections` to the user's mail and calendar, by address: `id`, `provider` (`google`, `microsoft` or `unknown`), `address`, `grants`, `state` (`connected`, `broken` with `why`, `disconnected` with `revoked`, or `unknown`), `also_on`, the other homes connected to the same Google account, which a disconnect ends too, by name, and `revoke_at`, where the user takes lexe.bot's access away at the provider, as they must for one disconnected but not revoked. Of the disconnected, only the home's last shows, while no other is to its account. Its `connect`: `can`, what it can connect as its session last said, `ready` with `providers` or `unavailable` with `why`, or null before it said, as while asleep; and `flow`, the flow this device runs on it, `provider`, `grants` and `state`, as a wallet's `connect.state`, with `expired` leaving the offer as it was, or null. Its `memory`: what its agent keeps about the user, which a new chat on it starts with: `text`, empty until written and once cleared, `max_len`, the most bytes it may hold, and `changed`, who changed it last (`by`: `agent` or `user`) and when (`at`, unix milliseconds), or null. None while a device that started without a copy of the log first catches up with it |
| `credits` | the credit, `balance_micro` in USD micro-dollars and `balance` in words; what the account may spend now, `spendable`, in words: while the plan is active, what is left of the week's allowance and the balance, else nothing; `out_of_credit` while the account can spend nothing, and `why_out`: `no_plan`, `lapsed`, `broken`, `used_up` (the week's allowance and the credit spent), `below_zero` (the plan active, and the credit below zero by what is left of the week's allowance, or more) or `unknown`, and the same in words, `why_out_message`, as a refusal for want of credit says it; the `plan` or null: `name`, `state` (`active`, `lapsed`, `broken` or `unknown`), `paid_until`, `renews_by` (`card`, `wallet`, or null where it lapses then), `renewal`, what its card offers: `renews`, "Renews on" `paid_until` with "Stop renewal", or `ends`, "Ends on" `paid_until` with "Resume renewal" while it is active and a saved card or the connected wallet can renew it, else null, `method` (`card`, `comp`, `dev`, `invoice`, `wallet` or `other`), while active its `allowance` (`percent_used`, `used_up`, `over`, what is owed past it in words, from 1% of it and a credit, else null, `resets_at`), and while lapsed its `comeback` (`months`, `price`, `paid_until`, `breaks_at`); the connected `wallet` or null: `kind` (`lexe`, `nwc` or `other`), `name`, `connected_at`, `expires_at`, and its `standing`: `ready`, `retrying` with `why` the plan's renewal failed and `at` when it is tried again, `revoked` with `why` or `expired`, either until connected again, or `unknown`, a standing this version doesn't know, of which a UI says nothing; the flow this device follows that connects a wallet, `connect`, or null: `by` (`lexe`, `nwc` with the `wallet` picked, null for a flow another page started, or `pasted`) and its `state`: `starting`, `open` with its `link` and `expires_at`, `completing`, `connected`, `rejected` with `why`, `expired`, or `failed` with an error; what the user `can` do, `plan`: `start`, `come_back`, `add_card` or `manage`, and how, of the offer's methods, now: `plan_by`, `card` unless managed at Stripe and `wallet` while the connected one is `ready` or `retrying` but doesn't renew the active plan already, and `top_up_by`, none without an active plan, and `wallet` only while it is `ready` or `retrying`; and `connect_wallet`, as the offer takes a wallet, for the plan or a top-up, whether or not one is connected; and the `offer`: `plan_price`, and a top-up's least, suggested and most, each in cents and in words; the `payment` this device started, or the one under way that it waits on, or null: its `purpose` (`plan` or `top_up`), `method`, `price` in dollars, the plan's `months`, what a top-up `buys` in credits, its cost in `sats` over Lightning once the server says, and its `state`: `starting`, `ready` with the page's `url` and `expires_at`, `charging`, `unconfirmed` with `cant_check`, `invoice` with the `invoice` to pay, its `sats` and `expires_at`, `paid` with the plan's new `paid_until` (null for a top-up, or a card saved alone), `failed` with an error, or `expired`; and the Customer Portal's page, `portal`, or null: `starting`, `ready` with its `url`, or `failed` with an error. Times are unix seconds. Read with the homes, every 30 s while `ready`, and at once when `sync` goes `live`, the history opens, a turn ends `no_credit` or a wake is refused for it. Null until the first read, unless the device kept the account's last read (under `credit`), which shows from the unlock until then, but wakes no home and starts no payment. A failed read shows no error, and keeps the last credit |
| `credit_history` | null until `open_credits`; then `credits` as of the first page or the account since, whichever is newer, the entries read so far, newest first (kind `payment`, `top_up`, `adjustment`, `compute`, `models` or `other`; `at` in unix seconds, for a day's sum its latest charge; `day` for a day's sum; `micro`, the whole of what was added or used, and `amount`, the same in words with its sign, but null for a `payment` for the plan; `paid`, what a payment or top-up paid, in dollars; a plan payment's `period`, `from` and `to`; for a day's sum, `from`: `allowance`, `credits`, or `both` with the part the credit paid, in words without a sign; `owed`, the part of a credit that paid what was owed, in words, from a credit, else null; an adjustment's `note`), `more`, `loading`, and the last read's `error` |
| `models` | the models a user may choose: id, name, and which is the default |
| `settings` | the default model, the approval mode (`ask` or `auto`), `send`: whether the agent sends mail and invites people without asking (`mode`, `ask` for a value this version doesn't know) and the words a UI shows for it (`label`, `detail` for its `mode`, and `confirm`'s `title`, `body` and `action`), whether homes may work unattended, and where the cloud home's key is kept for that (below), and whether the homes keep a memory (`memory`); null until unlocked |
| `routines` | every routine: its home, schedule, prompt, chat, enabled, `auto`, pending, last run, `waiting` while its run waits for the user to answer an approval: the `chat` it waits in, and `since` when; for a routine that runs once and never ran though its time passed, `missed`: `runs_when_on` while unattended wakes are off, as no home runs a routine then, or `wont_run` while it is off, each with its time `at`; and `waits_for_device` while its home's alarm finds no copy of the cloud home's key, or the cloud home never opened or has no computer, which only a device's wake makes it |
| `search` | `off` until a `search` asks for one; `searching` with the `query` and the `hits` so far, then `hits` with them and `more`, where it stopped at 50 with more to find. A hit is a chat the list shows, as it shows it now: `chat`, its `title`, and, where its text matched, an `excerpt`: up to 120 characters of the message around its first match, plain text, as spans, each `mark`ed or not |
| `composer` | an event: text and files to put in a chat's composer, after a rewind |
| `unsent` | an event: the text and files of a send the client refused, for the composer it came from, which takes them only while empty |
| `password_changed` | an event: how a `change_password` ended, with an error or null |
| `error` | an event: something that failed, for a moment's notice |

A block is a `user` message, a `pending_send`, an `assistant` reply, the
`reasoning` before it, a `tool_call` with its status and output, an `approval`,
an `offer`, a `question`, `pictures`, a `summary`, an `effect`, or a
`turn_end` that stopped, failed, ran out of credit (`no_credit`), or stopped
at the most model responses a turn takes (`steps`, with the count), which
the user's next message, such as "Continue", goes on from.
An `offer` is an `offer_connection` call, shown as a card in place of the
call and its approval: its `call`, the `home` whose `connect` it shows,
the `grant` offered, and its `state`: `waiting`, `connected` with the
`address` that grants it, `declined`, or `moved_on`, once a message took
the turn past it. Its "Not now" is `approve` of its `call` with `allow`
false.
A `question` is an `ask_user` call that ran, shown as a card in place of the
call: its `call`, the `question` and `options`, cleaned and bounded as the
tool takes them, and its `state`: `waiting`, or `answered` once a message
follows it, in the chat or being sent, with `picked`, the index of the
option the message's text is, or null. A tap on an option is a `send` of
its text.
`pictures` is a `show_pictures` call that showed some, shown as a card in
place of the call: its `call`, and its `pictures` in the order shown, each
a `file`, a JPEG or PNG of at most 1 MiB, that `download` gives, with its
`caption`, a label, and its page's `link`, which opens as a reply's link
does. A call whose result doesn't pair a blob with each picture it says it
showed stays a `tool_call`.
An answered approval's `at` is when it was answered, and its `by` names the
device that answered, if that was this one. Its `why` says why it asks where
neither the mode nor the tool has it ask, as for a command on a machine whose
sandbox is off, or is null.

`settings`' `deposit` is the copy of the cloud home's key that lets lexe.cloud
wake it with nobody present, on the key host lexe.cloud offers now: `kept`
until `expires_at`, `working`, `not_kept` with a reason (`never_opened`,
`failed` with an error, `waiting` or `turned_off`), or `off`, when no copy
lives anywhere the account knows of. `earlier_deposits` are copies on key
hosts that can no longer be reached, each until it expires. A UI words the
line under the switch from these and `unattended` together, and never says
that unattended wakes are off while a copy lives.

`ready`'s `sync` is how this device's copy of the log stands: `connecting`,
`live`, `offline` with an error while it tries again, or `refused` for good.
A server that can't be reached, or whose proxy answers in its place, is an
error of kind `network` that names the server and nothing of the network:
"Can't reach lexe.bot. Trying again." while `offline`, and "Can't reach
lexe.bot. Try again." where nothing tries again, as for a sign-in.
An `offline` sync tries again at once on focus or a request of the user's,
though no sooner than 5 s after the last try they made sooner.
The log is refused when the server's lost or changed records this device had
read, when this device's own records come back out of the order it wrote
them in, or in other bytes, when the log holds more than 10,000 records
that nobody signed, of which the device keeps only the hashes, and when this
device's copy would pass `Config.max_replica_bytes`: by default 2 GiB, twice
lexe.bot's quota for an account's log, and 512 MiB in a browser.
Of a record that the server sends again, the device also keeps only the hash.
A refusal lasts: after a restart or a reload, `sync` is `refused` with the
same error from the start, and nothing more is sent or read, until a sign-out
clears the device.
Its `withheld` counts records that the server held back, as the gaps in
their writers' counts show, and `forged` those in the log that their writers
didn't sign; the views show neither.

## Search

A search runs on the device, over what it holds, and nothing of it leaves
the device: no request carries the query or a hit, no log line at any level
names them, and the core forgets them once the query has no words.
It finds the chats the list shows, by title, and by the text of the user's
messages and the agent's answers on the branch each chat shows: not tool
calls or their results, reasoning, summaries, or files.
A query is searched by its first 256 characters, and of those its first 16
words; the rest is ignored, so a document pasted in costs no more than a
sentence.
A chat matches when its title holds every word of the query, or its title
and one message do, with one word at least in the message.
A word matches anywhere, in any order, so `book` finds `booked`, folding
case and accents: each letter is lowercased and decomposed, without its
combining diacritics (U+0300 to U+036F), so `cafe` finds `Café`.
`ß`, `ø` and `æ` stay themselves, and there is no stemming.
Title hits come first, then text hits, each newest first.
The text is searched in slices of 10 ms, so that a page's input and
rendering run between them, and a new query ends the last; it keeps no
index, folding each message afresh.
What the device holds is the log as read so far: a new device that is
still catching up finds only that, and a message's files are never read.

## Markdown

Replies, reasoning and summaries come as markdown blocks and inlines, already
parsed (`src/markdown.rs`): CommonMark, with GitHub's tables, strikethrough
and task lists, and `$` math.
A model's output is untrusted, so the tree is safe to render as it is:

- Raw HTML is text, and an HTML block is a code block.
- A link keeps its URL only for `http`, `https` and `mailto`; any other
  becomes its text.
- An image becomes a link to it, labelled with its alt text, and never loads.
- No link is inside another: an image inside a link is only its alt text.
- Quotes and lists nest at most 10 deep, and so do spans; deeper ones are
  flattened into their parent.

A streaming reply's blocks change only at its tail; the rest stay as they
were.
