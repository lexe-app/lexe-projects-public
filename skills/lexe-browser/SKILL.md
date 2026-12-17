---
name: lexe-browser
description: >-
  Drive the browser in a person's lexe.cloud desktop from their Mac with
  the `lexe-cloud browser` CLI: open pages, read them as lines with
  references, click, fill and select, carry files both ways, reach this
  computer's local servers, and keep a tab per session. Use when a task
  needs a website worked in the person's lexe.cloud desktop, such as a
  site they have signed in to there.
---

# The browser in a lexe.cloud desktop

A lexe.cloud desktop runs a Brave of its own, on the desktop's screen,
with a profile that keeps its sign-ins. `lexe-cloud browser` drives it
from this computer, one step a command.

The person signs in to sites themselves, at the desktop page of the
lexe.cloud web app (`/app/desktop`), where they see and use the same
browser. Never ask for a password and never type one: ask them to sign
in there, then carry on.

## Setting the CLI up

The person sets the CLI up once, on this computer, in three steps:

1. Install it. On a Mac with Apple silicon and Nix:
   `nix profile add 'github:lexe-app/lexe-projects-public?dir=lexe-cloud#lexe-cloud'`.
2. `lexe-cloud login`, then paste the account's root secret, as the web
   app's Copy button gives it. It doesn't show as it is pasted. The CLI
   signs in to lexe.cloud with a key made from it, to check that the
   account is there, then keeps it in a file only they can read. The
   root secret itself never leaves this computer.
3. `lexe-cloud skill install`, which installs this skill, as of the
   CLI's version.

`lexe-cloud browser ping` checks it all and prints the browser service's
version. When a step says to run `lexe-cloud login`, ask the person to
run it in a terminal. Never ask for the root secret, print it or send it
anywhere.

A step wakes the desktop if it sleeps. It verifies the desktop's host
after a wake, and otherwise every 10 minutes. A step that wakes or
verifies takes a few seconds, the others a second or less.

Each step takes these, as flags or from the environment, in place of
its defaults:

- `LEXE_CLOUD_URL` (`--url`): lexe.cloud's address,
  `https://app.lexe.cloud` unless given. `login` and `logout` take it
  too: each address has its own root secret.
- `LEXE_CLOUD_ROOT_SECRET_FILE` (`--root-secret-file`): a file holding
  the account's root secret, 64 hex characters, in place of the one
  `login` keeps. `lexe-cloud keygen -o <file>` writes a new account's
  root secret; `lexe-cloud pubkey <file>` prints the account's public
  key.
- `LEXE_CLOUD_LOG_POLICY` (`--log-policy`): the release log's policy
  file, by which the CLI verifies the desktop's host before it sends
  the host anything. The CLI has those of `https://app.lexe.cloud` and
  `https://staging.lexe.cloud` built in; another address needs one.

## Sessions

Each step runs in a session: `--session <name>` or
`LEXE_CLOUD_BROWSER_SESSION`, 1 to 64 bytes, `default` unless given. A
session has a tab of its own, which its first `open` takes: a blank tab
no session uses, if there is one, else a new one. Pick a name nobody
else would, so that you never act in another agent's tab.

The browser keeps 6 tabs at most, the person's among them. To make room
it closes first the tabs no step has used, so the person's own tabs go
before a session's: open few. It closes itself after an hour without a
step, and the next step starts it again.

## The loop

1. `lexe-cloud browser open <url>` prints the page's title and address.
2. `lexe-cloud browser snapshot -i` prints the things to act on, each
   with a reference such as `[e3]`. A step names it `e3` or `@e3`.
3. Act by reference: `click e3`, `fill e5 'text' --enter`,
   `select e7 'Large'`. An act prints the page it led to, or the lines
   that changed.
4. `read`, or `read --find <text>`, shows the rest. A read that stops
   short says where to go on: `--from <line>`.

A reference belongs to the page as last read. Once the page changes,
read it again before you act.

## Steps

As `lexe-cloud browser --help` gives them; `<ref>` is a reference.

- `ping`: check that the browser service in the desktop answers.
- `open <url>`: go to a page in the session's tab, opening one if it has
  none, and wait for it to load. `https://` if the address names no
  scheme.
- `back`, `forward`, `reload`: go back or forward a page, or load it
  anew.
- `snapshot [-i] [--find <text>] [--from <line>]`: print the page's
  lines; with `-i`, only the things to act on, under their headings.
- `read [-i] [--find <text>] [--from <line>]`: print the page's lines,
  or those that hold a text, ignoring case.
- `get text <ref>`, `get title`, `get url`: print a thing's line and the
  lines under it, the page's title, or its address.
- `click <ref>`: click a thing.
- `hover <ref>`: move the mouse onto a thing, as for a menu under it.
- `drag <ref> <ref>`: drag a thing onto another. Both must show at once.
- `check <ref>`: check a checkbox, radio button or switch, unless it is
  checked already. `uncheck <ref>` unchecks a checkbox or switch.
- `fill <ref> <text> [--enter]`: replace what a field holds with a text;
  `--enter` presses Enter after. No step adds to what a field holds.
- `press <key>`: press a key, to whatever has the focus: Enter, Escape,
  Tab, Shift+Tab, an arrow (ArrowUp), PageUp, PageDown, Home, End,
  Backspace, Delete or Space.
- `select <ref> <option>`: choose an option of a list, by the text it
  shows.
- `scroll <up|down|left|right> [pixels] [--in <ref>]`: scroll the page,
  or what holds a thing, by 300 pixels unless given.
- `screenshot [path] [--full]`: save a picture of the page as a PNG, and
  print where it went.
- `eval <script>`, or `eval --stdin`: run a script in the page and print
  what it gives, a string as it is and anything else as JSON.
- `upload <ref> <file>`, `download <name> [path]`: see Files.
- `tab list`, `tab new [url]`, `tab switch <n>`, `tab close <n>`: list
  the tabs by number; open a new tab, which becomes the session's; make
  a tab the session's; close a tab and list those left.
- `wait <ms>`, `wait --text <text>`, `wait --load`,
  `wait --selector <css>`: wait a time, or for a text on the page, its
  load, or a selector's match, for 25000 ms unless `--timeout <ms>` says
  otherwise.

Every step takes `--json`, to print its answer as JSON, and `--timing`.

## Files

- `upload <ref> <file>` puts a file from this computer, 16 MiB at most,
  into a file field, or into the file chooser that a click on the thing
  opens. The page sees the file's name.
- When a step makes the page download a file, the step prints
  `(Downloaded <path>: <bytes> bytes.)`. `download <name> [path]` then
  copies the file from the desktop's Downloads folder to this computer
  and prints where it went. It copies 1 GiB at most unless
  `--max-size <bytes>` allows more, and never writes over a file.

## A server on this computer

In the desktop, `localhost` is the desktop. To test a server running
here, such as a dev server at `localhost:5173`, start a forward before
the steps that need it, as a background task that keeps running:

```sh
lexe-cloud browser port-forward 5173 8080
```

Once it prints `Forwarding localhost:5173 in your desktop to
localhost:5173 here.`, `open http://localhost:5173` reaches this
computer's server. It takes up to 8 ports, each 1024 or above, and runs
until Ctrl-C or until the desktop sleeps, which it doesn't keep awake. A
page that can't connect means the forward has ended: start it again.

## When a step fails

It prints `error: ` and the reason on stderr, and exits 1. The reason's
last sentence says what to do next: do that. For instance:

- "That reference is of a page that has changed: read the page again for
  its references now."
- "The session has no tab: open a page, or switch to a tab, first"
- "There is no tab 4: `tab list` lists the tabs."
- "The browser didn't answer in time. If the page hangs, close its tab
  (`tab list`, then `tab close`), then `open` the page again."
- Closing the browser's last tab closes the browser too: "opening a page
  starts it again".
- "Your desktop is slow to start. Try again in a moment"
