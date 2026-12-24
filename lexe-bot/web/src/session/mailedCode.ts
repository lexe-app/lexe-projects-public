/**
 * A mailed code's hand-off, from the page that the mail's link opens,
 * `/code#<code>`, to the tab of this browser that waits for the code, which
 * then enters it itself. It goes two ways, both within this origin, as a
 * phone's browser may have frozen or dropped the waiting tab: a message on
 * a `BroadcastChannel`, which a tab waiting now takes the code from; and a
 * record in `localStorage`, which a waiting tab takes as it next loads,
 * shows or sees the record change. Either way the tab answers on the
 * channel. The two tabs may run different builds. A code alone opens
 * nothing: its flow is in the waiting tab alone.
 */

import { CODE_TTL_MS } from "./codeStep";

/**
 * Where the link's page posts `{ kind: "code", id, code }`, and the tab that
 * takes the code answers `{ kind: "taken", id }`.
 */
const CHANNEL = "lexe-bot:mailed-code";
/**
 * The link's page's record, `{ code, at, id }`: when the page got the code,
 * and the id its message has, which an older build's record lacks.
 */
const KEY = "lexe-bot:mailed-code";
/** How long the link's page waits before it says that no tab answered. */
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
 * for it, and calls `settled` with whether one took it: with false once
 * none has answered in time, and with true when one takes it, then or
 * later. It listens until the record is too old to take, or until the
 * function it returns stops it.
 */
export function handOver(
  code: string,
  settled: (taken: boolean) => void,
): () => void {
  const id = crypto.randomUUID();
  // Listens before it writes the record, which a tab may take at once.
  const channel = new BroadcastChannel(CHANNEL);
  const unanswered = setTimeout(() => settled(false), ANSWER_MS);
  const expired = setTimeout(() => stop(), CODE_TTL_MS);
  const stop = () => {
    clearTimeout(unanswered);
    clearTimeout(expired);
    channel.close();
  };
  channel.onmessage = ({ data }) => {
    if (data?.kind !== "taken" || data.id !== id) return;
    stop();
    settled(true);
  };
  write(JSON.stringify({ code, at: Date.now(), id }));
  channel.postMessage({ kind: "code", id, code });
  return stop;
}

/**
 * At a code step whose code was mailed at `since`, in ms: calls `take` with
 * each code that the link's page hands over, and answers the page, until the
 * function this returns stops it. A code handed over twice, by the message
 * and the record, is taken and answered once. A record from before `since`
 * is another step's, such as one whose code was entered in the app, so it is
 * deleted unread.
 */
export function takeCodes(
  since: number,
  take: (code: string) => void,
): () => void {
  const channel = new BroadcastChannel(CHANNEL);
  let last: string | null = null;
  let answered: unknown;
  /** Takes `code`, handed over as `id`, if the page gave one. */
  const taken = (code: string, id: unknown) => {
    write(null);
    if (id !== answered) {
      answered = id;
      if (id !== undefined) channel.postMessage({ kind: "taken", id });
    }
    if (code === last) return;
    last = code;
    take(code);
  };

  channel.onmessage = ({ data }) => {
    const code = typeof data?.code === "string" ? parseCode(data.code) : null;
    if (data?.kind !== "code" || !code) return;
    taken(code, data.id);
  };
  const fromRecord = () => {
    const kept = keptCode(since);
    if (kept) taken(kept.code, kept.id);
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
 * The code that the record holds, and its hand-over's id, if the page got
 * it since `since` and less than a code's life ago. Any other record is
 * deleted unread.
 */
function keptCode(since: number): { code: string; id: unknown } | null {
  let kept: { code?: unknown; at?: unknown; id?: unknown } | null = null;
  try {
    kept = JSON.parse(localStorage.getItem(KEY) ?? "null");
  } catch {
    // Unreadable, so deleted below.
  }
  if (kept === null) return null;
  const { code, at, id } = kept;
  const fresh =
    typeof at === "number" && at >= since && Date.now() - at < CODE_TTL_MS;
  const parsed = typeof code === "string" && fresh ? parseCode(code) : null;
  if (!parsed) {
    write(null);
    return null;
  }
  return { code: parsed, id };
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
