/** Formatting for display. */

/** This device's IANA time zone, e.g. `Europe/Lisbon`, as the page loaded. */
export const LOCAL_TZ = Intl.DateTimeFormat().resolvedOptions().timeZone;

/** `count` and `noun`, plural as needed: `1 line`, `3 lines`. */
export function plural(count: number, noun: string): string {
  return `${count.toLocaleString("en")} ${noun}${count === 1 ? "" : "s"}`;
}

const TIME: Intl.DateTimeFormatOptions = { hour: "numeric", minute: "2-digit" };
const DATE_TIME: Intl.DateTimeFormatOptions = {
  month: "short",
  day: "numeric",
  ...TIME,
};

/**
 * When `at` (unix ms) was: `9:14 AM` today, else `Nov 12, 9:14 AM`, as en-US
 * writes them.
 */
export function when(at: number, now = Date.now()): string {
  const today = new Date(at).toDateString() === new Date(now).toDateString();
  return formatter(today ? TIME : DATE_TIME).format(at);
}

/**
 * How long a wait that began at `since` has run at `now` (unix ms): none
 * under 5 s, then `12 s`, `1 min 5 s` or `2 h 3 min`, as the app says it.
 */
export function waited(since: number, now: number): string | null {
  const s = Math.floor((now - since) / 1_000);
  if (s < 5) return null;
  if (s < 60) return `${s} s`;
  const min = Math.floor(s / 60);
  if (min < 60) return s % 60 ? `${min} min ${s % 60} s` : `${min} min`;
  const h = Math.floor(min / 60);
  return min % 60 ? `${h} h ${min % 60} min` : `${h} h`;
}

/**
 * When `at` (unix ms) was, at `now`, as words after a verb: `just now` under
 * a minute, `5 min ago` under an hour, `at 9:14 AM` earlier the same day, else
 * `on Nov 12`, as en-US writes them. A time after `now` is `just now`.
 */
export function whenAgo(at: number, now: number): string {
  const min = Math.floor((now - at) / 60_000);
  if (min < 1) return "just now";
  if (min < 60) return `${min} min ago`;
  const today = new Date(at).toDateString() === new Date(now).toDateString();
  return today ? `at ${time(at)}` : `on ${day(at, { now })}`;
}

/** `at` (unix ms)'s time of day: `9:14 AM` in en-US, `09:14` in en-GB. */
export function time(at: number): string {
  return formatter(TIME).format(at);
}

/**
 * `at` (unix ms)'s weekday and time of day in the IANA time zone `zone`:
 * `Wednesday, 1:04 PM` in en-US, `Wednesday, 13:04` in en-GB; null if the
 * browser doesn't know `zone`.
 */
export function weekdayAndTime(at: number, zone: string): string | null {
  try {
    const weekday = formatter({ weekday: "long", timeZone: zone }).format(at);
    return `${weekday}, ${formatter({ ...TIME, timeZone: zone }).format(at)}`;
  } catch {
    return null;
  }
}

/**
 * The browser's language, or `undefined`, for `Intl`'s own default, if
 * `Intl` refuses it as no language tag. Some webviews and headless browsers
 * give an empty one.
 */
export function browserLanguage(): string | undefined {
  try {
    return Intl.getCanonicalLocales(navigator.language)[0];
  } catch {
    return undefined;
  }
}

const formats = new Map<string, Intl.DateTimeFormat>();

/**
 * A formatter of `options` in the browser's language, made once per language
 * and options, so that dates and times read as the browser writes them. The
 * words around them stay English.
 */
function formatter(options: Intl.DateTimeFormatOptions): Intl.DateTimeFormat {
  const language = browserLanguage();
  const key = `${language} ${JSON.stringify(options)}`;
  let made = formats.get(key);
  if (!made) {
    made = new Intl.DateTimeFormat(language, options);
    formats.set(key, made);
  }
  return made;
}

/**
 * The day `at` (unix ms) falls on, in UTC or the local time zone: `Nov 12`,
 * or `Nov 12, 2025` in another year than `now`'s, as en-US writes them.
 */
export function day(
  at: number,
  { utc = false, now = Date.now() }: { utc?: boolean; now?: number } = {},
): string {
  return formatter(dayOptions(at, now, utc)).format(at);
}

/**
 * The day and the time `at` (unix ms) falls on, joined as the browser's
 * language joins them: `Nov 12, 9:14 AM`, or `Nov 12, 2025, 9:14 AM` in
 * another year than `now`'s, as en-US writes them.
 */
export function dayAndTime(
  at: number,
  { now = Date.now() }: { now?: number } = {},
): string {
  return formatter({ ...dayOptions(at, now, false), ...TIME }).format(at);
}

/** `day`, kept on one line: `Jan 5, 2027`, its spaces unbreakable. */
export function dayOnOneLine(
  at: number,
  options: { now?: number } = {},
): string {
  return day(at, options).replaceAll(" ", "\u00a0");
}

/**
 * `dayAndTime`, its day and its time each kept on one line: `Dec 17, 9:00
 * AM` breaks only after the comma.
 */
export function dayAndTimeOnOneLine(
  at: number,
  options: { now?: number } = {},
): string {
  return dayAndTime(at, options).replace(/(?<!,) /g, "\u00a0");
}

/** The options of `day`, which name the year only if it isn't `now`'s. */
function dayOptions(
  at: number,
  now: number,
  utc: boolean,
): Intl.DateTimeFormatOptions {
  const year = (ms: number) =>
    utc ? new Date(ms).getUTCFullYear() : new Date(ms).getFullYear();
  return {
    month: "short",
    day: "numeric",
    year: year(at) === year(now) ? undefined : "numeric",
    timeZone: utc ? "UTC" : undefined,
  };
}

/** `text` as a sentence of its own: trimmed, and ending in a full stop. */
export function sentence(text: string): string {
  const trimmed = text.trim();
  return /[.!?]$/.test(trimmed) ? trimmed : `${trimmed}.`;
}

/** Names as a person lists them: `shell`, `shell and search`, `a, b and c`. */
export function listed(names: readonly string[]): string {
  if (names.length < 2) return names.join("");
  return `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

/**
 * A model's cost against the cheapest model's, as a multiplier: to one
 * decimal, a whole number without its `.0`, and from 10 up whole: `1x`,
 * `3.5x`, `12x`.
 */
export function multiplier(cost: number): string {
  return `${times(cost)}x`;
}

/**
 * A model's cost against the cheapest model's, as a picker's row ends:
 * `Cheapest` where its multiplier is `1x`, else `3.5x the price`.
 */
export function relativePrice(cost: number): string {
  const shown = multiplier(cost);
  return shown === "1x" ? "Cheapest" : `${shown} the price`;
}

function times(cost: number): string {
  const tenths = Math.round(cost * 10) / 10;
  return String(tenths < 10 ? tenths : Math.round(cost));
}
