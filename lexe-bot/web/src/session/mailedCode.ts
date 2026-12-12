/**
 * A mailed code's hand-off, from the page that the mail's link opens,
 * `/code#<code>`, to the tab of this browser that waits for the code, which
 * then enters it itself. It goes two ways, both within this origin, as a
 * phone's browser may have frozen or dropped the waiting tab: a message on
 * a `BroadcastChannel`, which a tab waiting now answers as it takes the
 * code; and a record in `localStorage`, which a waiting tab takes as it
 * next loads, shows or sees the record change. A code alone opens nothing:
 * its flow is in the waiting tab alone.
 */

import { CODE_TTL_MS } from "./codeStep";

/**
 * Where the link's page posts `{ kind: "code", id, code }`, and the tab that
 * takes the code answers `{ kind: "taken", id }`.
 */
const CHANNEL = "lexe-bot:mailed-code";
/** The link's page's record, `{ code, at }`: when the page got the code. */
const KEY = "lexe-bot:mailed-code";
/** How long the link's page waits for a waiting tab to answer. */
const ANSWER_MS = 500;

/**
 * `text`, a link's fragment, as a code, in lowercase as mails print it: six
 * letters and digits, or eight with a dash after the fourth, which `text`
 * may lack. Null for anything else.
 */
export function parseCode(text: string): string | null {
  const code = text.trim().toLowerCase();
  if (/^[a-z0-9]{6}$/.test(code)) return code;
  const halves = /^([a-z0-9]{4})-?([a-z0-9]{4})$/.exec(code);
  return halves ? `${halves[1]}-${halves[2]}` : null;
}

/**
 * On the link's page: hands `code` to the tab of this browser that waits
 * for it. Whether one took it at once; if none did, the record waits for
 * one.
 */
export function handOver(code: string): Promise<boolean> {
  write(JSON.stringify({ code, at: Date.now() }));
  const id = crypto.randomUUID();
  const channel = new BroadcastChannel(CHANNEL);
  return new Promise((resolve) => {
    const done = (taken: boolean) => {
      clearTimeout(timer);
      channel.close();
      resolve(taken);
    };
    const timer = setTimeout(() => done(false), ANSWER_MS);
    channel.onmessage = ({ data }) => {
      if (data?.kind === "taken" && data.id === id) done(true);
    };
    channel.postMessage({ kind: "code", id, code });
  });
}

/**
 * At a code step whose code was mailed at `since`, in ms: calls `take` with
 * each code that the link's page hands over, and answers the page, until the
 * function this returns stops it. A code handed over twice, by the message
 * and the record, is taken once. A record from before `since` is another
 * step's, such as one whose code was entered in the app, so it is deleted
 * unread.
 */
export function takeCodes(
  since: number,
  take: (code: string) => void,
): () => void {
  let last: string | null = null;
  const taken = (code: string) => {
    write(null);
    if (code === last) return;
    last = code;
    take(code);
  };

  const channel = new BroadcastChannel(CHANNEL);
  channel.onmessage = ({ data }) => {
    const code = typeof data?.code === "string" ? parseCode(data.code) : null;
    if (data?.kind !== "code" || !code) return;
    taken(code);
    channel.postMessage({ kind: "taken", id: data.id });
  };
  const fromRecord = () => {
    const code = keptCode(since);
    if (code) taken(code);
  };
  const onStorage = (e: StorageEvent) => {
    if (e.key === KEY && e.newValue) fromRecord();
  };
  const onShow = () => {
    if (document.visibilityState === "visible") fromRecord();
  };
  addEventListener("storage", onStorage);
  addEventListener("pageshow", fromRecord);
  document.addEventListener("visibilitychange", onShow);
  fromRecord();
  return () => {
    channel.close();
    removeEventListener("storage", onStorage);
    removeEventListener("pageshow", fromRecord);
    document.removeEventListener("visibilitychange", onShow);
  };
}

/**
 * The code that the record holds, if the page got it since `since` and less
 * than a code's life ago. Any other record is deleted unread.
 */
function keptCode(since: number): string | null {
  let kept: { code?: unknown; at?: unknown } | null = null;
  try {
    kept = JSON.parse(localStorage.getItem(KEY) ?? "null");
  } catch {
    // Unreadable, so deleted below.
  }
  if (kept === null) return null;
  const { code, at } = kept;
  const fresh =
    typeof at === "number" && at >= since && Date.now() - at < CODE_TTL_MS;
  const parsed = typeof code === "string" && fresh ? parseCode(code) : null;
  if (!parsed) write(null);
  return parsed;
}

/** Keeps `json` as the record, or with null deletes it. */
function write(json: string | null): void {
  try {
    if (json === null) localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, json);
  } catch {
    // Storage is off: only the message hands the code over.
  }
}
