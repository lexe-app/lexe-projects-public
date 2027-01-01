# Sample logs

Logs as lexe.bot's server gives them, each beside the summary of what it
says, which every reader of every release must read it to. They hold the
reducer's rules still: SPEC section 5, "The rules never change".

- `<name>.log` is the log. `seed` is the test account's seed, from which
  its keys derive as `src/keys.rs` says: the account key, which signs
  devices' records, and the agent secret, whose log key seals every record
  and whose home key signs the cloud home's. A machine home's key and a
  device's own, random in use, are fixed seeds in the generator. `epoch` is
  the log's. Then each record, one to a line: its sequence number, then its
  sealed bytes in hex. A line starting with `#` says what the record after
  it is.
- `<name>.json` is its summary (`src/log/samples.rs`).

The keys are test keys, for these logs alone.

## The samples

- `chats`: a chat's life. Every kind of node and every request about a
  chat, each answered as its kind is: a turn through an approval, a send
  stopped, an edit failed, a regeneration out of credit, a rewind, a
  rename, a change of model, and a fork onto another home that shares the
  first chat's nodes. A user node's author, from its request or its home;
  a turn left running at a signed gate.
- `homes-and-routines`: routines and their runs, auto or not, run once
  per occurrence and only while enabled; connections, a disconnection
  final; deposits, the latest of each key host last; a home retired, which
  cancels its requests and is final; a home's key, which never changes.
- `rejections`: every rule of a record's writer, of what it names and of
  where a chat grows, one rejected record each, and what a deleted chat
  and a cancelled request leave.
- `answers`: which record answers which request. A stray of every kind,
  answers before their requests, answers to cancelled, refused, rejected
  and unwritten requests, and a request of a kind no release knows, routed
  by its home and chat and refused by an ack, as a home that doesn't know
  it refuses it.
- `counts-and-unknowns`: writers' counts, replayed, skipped and at the
  largest; records that don't open or aren't records; a `v` that isn't 1;
  and kinds, values and fields no release knows, which readers keep.
- `signatures-and-epochs`: records dropped without counting for their
  writer: a home's before a home record names it, one a host signed as
  another home, and one of another epoch.
- `memory`: each home's memory, from a device or the home itself, the
  latest winning; one from another home, or for a home unknown or
  retired, rejected; one over the cap, cut at a character's edge; a
  field no release knows, kept; and memory turned off in the settings.
- `about`: what the user set about themselves, from a device and from
  homes, the latest winning, with who last changed each field; a field no
  release knows, kept; and a retired home's, rejected.
- `titles`: a chat the home titles after its first turn, with a `chat`
  record that answers nothing: it changes the title, keeps the model a
  change of model set, and leaves a message waiting.
- `runs-by-hand`: a routine run by hand, answered by its home's run of it
  and an ack, with no routine record; and one naming a chat, and one of a
  routine the home doesn't have, each refused by an ack.
- `secrets`: each home's secrets, by name, the latest winning: kept,
  replaced, deleted, and deleted though never kept; one from another home
  or a device, rejected; and one with a use no release knows, kept.
- `erasing`: a deleted chat erased, but for the messages a fork of it
  still shows, and a home's memories from before a clear: husks where the
  records stood, and a purge that names them and the one file only they
  referred to. Husks that don't hold, dropped: a home's, one at another
  number, one for a `home` record, one with content. A husk of list 2,
  a later list to the release that wrote this sample, read as its record;
  and purges that break the rules, rejected.
- `previews`: a gated call whose node says what it will do, approved and
  run, then its chat deleted and erased with husks of list 2, which empty
  the call's preview too. Husks of the call that keep its preview, of
  list 2 and of list 1, dropped; a husk of list 1 of a call without one,
  as an older device writes it, and a husk of the last list there can
  be, 255, with a field no release knows, checked by its kind alone, each
  read as its record.
- `reads`: how far the user saw each chat, from two devices: the largest
  number a chat's reads name, a lower one written late changing nothing,
  and the first read's number, where reads start. A read of a number not
  below its own, and a home's, rejected; and reads of a chat not created,
  or deleted, keeping nothing.
- `tries`: routines that are off, tried by hand: a home's request that
  names the routine it tries, pending as the routine's run would be,
  unasked or asking as the routine's `auto` says, and moving no last run.
  A device's request that names one, pending as an ordinary request. A
  try's chat deleted and erased with husks of list 3, which keep the
  routine the try names.
- `bots`: chats their home made bots: a chat's latest bot record winning,
  a bot one since the record that made it one, a ghost of a color and a
  shape no release knows kept as written, and a bot made a chat again. A
  deleted chat's bot, remembered; and bot records from another writer, or
  of a chat not created or deleted, rejected. A device's `set_bot`,
  routed by its record's chat, one a pending `new_chat` asks for too, and
  answered by an ack after the home's `chat` and `bot` records. A bot
  pinned since the record that pinned it. Pinned bots in the order of the
  latest of the devices' `bot_order` records, which keeps the bots pinned
  as of it, and a home's order rejected.
- `connectors`: each home's connectors, the latest record for one winning:
  a listed service and an address the person added, one asked to sign in
  again, and one removed by a device's `remove_connector`, which the
  `connector` record that removes it answers, after which it is final.
  The tools a device allows in `tool_allow` records, the latest for a
  connector winning. Connectors of another writer, or moved to another
  home, rejected; and a home's allowance, or one for a connector not
  known, another home's or removed, rejected. A connector with a state
  and a field no release knows.
- `usage`: what a chat's model calls used that no node keeps, in `usage`
  records from the chat's home: a prefill's and a title's, naming the
  message, and a summary's, naming the summary, summed by node and model,
  saturating. A device's record, one naming another chat's node, and one
  naming a node not known, rejected.
- `device-signatures`: devices' records with their own signatures. Some
  hold, one of them over a field no release knows. The others are copied
  from another record, followed by a field, given twice, or none, and one
  is only quoted in a message. None changes what its record says. Such a
  record erased, its husk without the signature; and husks with one:
  dropped, as the first releases don't know the field, and of a later list,
  read as its record.
- `levels`: chats' levels, each the least private that any of the chat's
  `chat` records names. A chat from before levels, which has none; a TEE
  chat that a record without a level, or with a more private one, leaves
  TEE, and a less private one makes ZDR; a level no release knows, read
  as unchecked; and a chat from before levels that its next turn, on a
  ZDR model, makes ZDR, which it stays back on a TEE model.
- `efforts`: chats' efforts, each the one that the chat's latest `chat`
  record names. One that a `new_chat` named, changed by a device's
  `set_effort` and put back to the model's default by another, each
  answered by an ack after the home's `chat` record; and one that a chat
  takes from the settings.
- `privacy`: a device unlocks, sets a model and allows memory. After a
  relock another device's offline restriction holds and its queued unlock
  does not. An older device sets the locked model.
- `select-model`: a home refuses each model selection with an ack,
  including a request with no chat. The chat keeps its original model.
- `memory-entries`: a home's memory as entries. A text's lines, which
  wait, entered by the home and by a device, each once and only of the
  home's latest text. Entries added, changed and bumped, with when each
  was recorded and when it last came up, which a record written earlier
  moves back by nothing; one removed, for good; and a change of a kind no
  release knows, which changes nothing. One from another home, or for a
  home unknown or retired, rejected; one over the cap, cut at a
  character's edge; and a text that replaces a home's entries.
- `erased-entries`: a home's memory erased with husks of list 11, which
  began with the `memory_entry` record: a text whose lines were all
  entered, with the text before it, and the records of entries that the
  memory holds no more, removed or never made, while a rejected `add`
  that names a living entry's line stays. Husks of a memory's entries
  that don't hold, dropped: one of list 10, one that holds a text, and
  one of list 11 of a change no release knows. A husk of the last list
  there can be, 255, of such a change, read as its record; and the memory
  going on from its husks.
- `own-chats`: a routine with no chat that is to have its own, by name:
  its run makes the chat, and the home's `routine` record, which answers
  nothing, names it in place of the ask. The next run posts there, and the
  routine names the chat still once it is deleted. One that names a chat
  and asks for its own too, with a field there no release knows, kept.

## Adding samples

The core's tests read each sample to its summary through the reducer
alone, and the client's and `lexebot`'s through their readers and their
replicas. A test fails if a kind of record, request or node, a rejection,
a stray answer or a cause of a drop is in no sample: a release that adds
one adds a sample with it.

The generator (`src/log/samples/generate.rs`) writes the samples from
fixed seeds, ids and times:

    cargo test -p lexe-bot-core --lib -- log::samples::generate --ignored

It writes a sample whose files aren't here, and leaves the others as they
are. Until lexe.bot's first release, `LEXE_BOT_REGENERATE_LOGS=1` has it
write them all again, as the format settles. After that release, never:
a sample that a release reads to another summary shows a broken release,
not a sample to change.

Kinds, values and fields named `unknown_…` stand for a later release's,
so no release gives anything such a name.
