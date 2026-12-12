/** Routines' schedules: how they read, and the ones the form makes. */

import type { ScheduleView } from "../../wasm/lexe_bot_wasm.js";
import { browserLanguage, dayAndTime, LOCAL_TZ } from "../lib/format";

/**
 * What the form offers: once, every day, every weekday, some days of the
 * week, or any cron.
 */
export type Repeat = "once" | "daily" | "weekdays" | "weekly" | "cron";

/**
 * The form's fields: `date` and `time` as a date and a time input give
 * them, in this device's zone, `days` a weekly routine's days of the week,
 * as cron numbers them from Sunday as 0, in order, and `expr` a cron
 * expression.
 */
export type ScheduleFields = {
  repeat: Repeat;
  date: string;
  time: string;
  days: readonly number[];
  expr: string;
};

/** The fields of a new routine's form. */
export const NEW_FIELDS: ScheduleFields = {
  repeat: "daily",
  date: "",
  time: "09:00",
  days: [],
  expr: "",
};

/** The schedule the form describes, or null if what it needs is missing. */
export function makeSchedule({
  repeat,
  date,
  time,
  days,
  expr,
}: ScheduleFields): ScheduleView | null {
  if (repeat === "once") {
    const at = new Date(`${date}T${time}`).getTime();
    return Number.isNaN(at) ? null : { kind: "at", at };
  }
  if (repeat === "cron") {
    return expr.trim()
      ? { kind: "cron", expr: expr.trim(), tz: LOCAL_TZ }
      : null;
  }
  const [hour, minute] = time.split(":").map(Number);
  if (!Number.isInteger(hour) || !Number.isInteger(minute)) return null;
  const week =
    repeat === "daily"
      ? "*"
      : repeat === "weekdays"
        ? "1-5"
        : [...days].sort((a, b) => a - b).join();
  if (!week) return null;
  return { kind: "cron", expr: `${minute} ${hour} * * ${week}`, tz: LOCAL_TZ };
}

/**
 * How a schedule reads: its `words`, then for a cron they don't cover, its
 * expression as `code`, then a `zone` other than this device's, as
 * ` (Asia/Tokyo)`.
 */
export type ScheduleText = { words: string; code: string | null; zone: string };

/**
 * How `schedule` reads: `Every day at 9:00 AM`, `Once, Nov 14, 9:00 AM`, with
 * the year in another year than this one.
 */
export function describeSchedule(schedule: ScheduleView): ScheduleText {
  switch (schedule.kind) {
    case "at":
      return {
        words: `Once, ${dayAndTime(schedule.at)}`,
        code: null,
        zone: "",
      };
    case "cron": {
      const zone = schedule.tz === LOCAL_TZ ? "" : ` (${schedule.tz})`;
      const words = cronWords(schedule.expr);
      if (words) return { words, code: null, zone };
      return { words: "Custom schedule", code: schedule.expr, zone };
    }
    case "unknown":
      return {
        words: "On a schedule this app can't show",
        code: null,
        zone: "",
      };
  }
}

/** `text` as plain text, its code as it is. */
export const scheduleLine = ({ words, code, zone }: ScheduleText) =>
  `${words}${code === null ? "" : ` ${code}`}${zone}`;

/** The days of the week, as cron numbers them, from Sunday. */
export const WEEKDAYS = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
];

/**
 * The words for cron expression `expr`, as the home reads it, or null for
 * one they don't cover. Each reads as one of: `Every day at 9:00 AM`,
 * `Weekdays at 9:00 AM`, `Weekends at 9:00 AM`, `Every Monday and Thursday
 * at 9:00 AM`, `Monthly on the 1st at 9:00 AM`, `Every hour at :15`,
 * `Every 2 hours`, `Every 15 minutes`, with times as `timeOfDay` writes
 * them.
 */
export function cronWords(expr: string): string | null {
  const fields = expr.trim().split(/\s+/);
  if (fields.length !== 5) return null;
  const minutes = cronValues(fields[0], 0, 59);
  const hours = cronValues(fields[1], 0, 23);
  const days = cronValues(fields[2], 1, 31);
  const months = cronValues(fields[3], 1, 12);
  const weekdays = cronValues(fields[4], 0, 7);
  if (!minutes || !hours || !days || !months || !weekdays) return null;
  // With both day fields restricted, a day that matches either runs, which
  // none of the words say; nor do they name months.
  const bothDays = fields[2] !== "*" && fields[4] !== "*";
  if (bothDays || months.length < 12) return null;

  // Sunday is 0 and 7.
  const week = [...new Set(weekdays.map((day) => day % 7))];
  const daily = days.length === 31 && week.length === 7;
  const pad = (n: number) => String(n).padStart(2, "0");
  const one = (values: number[]) => (values.length === 1 ? values[0] : null);
  const minute = one(minutes);
  const hour = one(hours);

  if (minute !== null && hour !== null) {
    const at = `at ${timeOfDay(hour, minute)}`;
    if (daily) return `Every day ${at}`;
    if (week.length < 7) return `${weekdayWords(week)} ${at}`;
    return days.length === 1
      ? `Monthly on the ${ordinal(days[0])} ${at}`
      : null;
  }
  if (!daily) return null;
  if (minute !== null) {
    const past = minute === 0 ? "" : ` at :${pad(minute)}`;
    if (hours.length === 24) return `Every hour${past}`;
    const every = cycle(hours, 24);
    return every === null ? null : `Every ${every} hours${past}`;
  }
  const every = hours.length === 24 ? cycle(minutes, 60) : null;
  return every === null ? null : `Every ${every} minutes`;
}

/**
 * A time of day as this browser's locale writes it: `9:05 AM` in en-US,
 * `09:05` in en-GB or de-DE.
 */
function timeOfDay(hour: number, minute: number): string {
  return new Date(Date.UTC(2000, 0, 1, hour, minute)).toLocaleTimeString(
    browserLanguage(),
    { timeStyle: "short", timeZone: "UTC" },
  );
}

/**
 * The values of cron field `field` from `min` to `max`, in order, as the
 * home reads it: `*`, or a list of values and ranges, each optionally
 * stepped. Null if it doesn't parse.
 */
function cronValues(field: string, min: number, max: number): number[] | null {
  const values = new Set<number>();
  for (const part of field.split(",")) {
    const parsed = /^(?:\*|(\d+)(?:-(\d+))?)(?:\/(\d+))?$/.exec(part);
    if (!parsed) return null;
    const [, from, to, by] = parsed;
    const start = from === undefined ? min : Number(from);
    const end = from === undefined ? max : Number(to ?? from);
    const step = Number(by ?? 1);
    if (start < min || end > max || start > end || step === 0) return null;
    for (let value = start; value <= end; value += step) values.add(value);
  }
  return [...values].sort((a, b) => a - b);
}

/** N, if `values` are every Nth of a cycle of `period` from 0, for N over 1. */
function cycle(values: number[], period: number): number | null {
  const n = values.length > 1 ? values[1] : 0;
  const even = values.every((value, i) => value === i * n);
  return n > 1 && even && n * values.length === period ? n : null;
}

/**
 * The days of the week, as cron numbers them, in the order this browser's
 * language puts them: from Monday where the browser can't say.
 */
export function weekOrder(): number[] {
  const language = new Intl.DateTimeFormat(browserLanguage()).resolvedOptions()
    .locale;
  // `getWeekInfo` replaced the `weekInfo` getter, and some browsers have
  // neither.
  type Week = { firstDay: number };
  const locale = new Intl.Locale(language) as Intl.Locale & {
    getWeekInfo?: () => Week;
    weekInfo?: Week;
  };
  const week = locale.getWeekInfo?.() ?? locale.weekInfo;
  // Intl numbers the days from Monday as 1 to Sunday as 7.
  const first = (week?.firstDay ?? 1) % 7;
  return WEEKDAYS.map((_, i) => (first + i) % 7);
}

/** How some days of the week, by cron number, read: Monday first. */
function weekdayWords(week: number[]): string {
  const days = [...week].sort((a, b) => ((a + 6) % 7) - ((b + 6) % 7));
  if (days.join() === "1,2,3,4,5") return "Weekdays";
  if (days.join() === "6,0") return "Weekends";
  const names = days.map((day) => WEEKDAYS[day]);
  const last = names.pop();
  return `Every ${names.length ? `${names.join(", ")} and ${last}` : last}`;
}

/** `day` of a month as an ordinal: 1st, 2nd, 3rd, 4th, 11th, 21st. */
function ordinal(day: number): string {
  const teen = Math.floor(day / 10) === 1;
  return `${day}${teen ? "th" : (["th", "st", "nd", "rd"][day % 10] ?? "th")}`;
}

/**
 * The form's fields for `schedule`, or null if the form can't show it: a
 * schedule of a kind this app doesn't know, or one in another zone.
 */
export function scheduleFields(schedule: ScheduleView): ScheduleFields | null {
  const pad = (n: number | string) => String(n).padStart(2, "0");
  switch (schedule.kind) {
    case "at": {
      const at = new Date(schedule.at);
      const [y, m, d] = [at.getFullYear(), at.getMonth() + 1, at.getDate()];
      const date = `${y}-${pad(m)}-${pad(d)}`;
      const time = `${pad(at.getHours())}:${pad(at.getMinutes())}`;
      return { ...NEW_FIELDS, repeat: "once", date, time };
    }
    case "cron": {
      if (schedule.tz !== LOCAL_TZ) return null;
      const daily = dailyTime(schedule.expr);
      if (!daily) return { ...NEW_FIELDS, repeat: "cron", expr: schedule.expr };
      const { minute, hour, week } = daily;
      const time = `${pad(hour)}:${pad(minute)}`;
      if (week.length === 7) return { ...NEW_FIELDS, repeat: "daily", time };
      if (week.join() === "1,2,3,4,5") {
        return { ...NEW_FIELDS, repeat: "weekdays", time };
      }
      return { ...NEW_FIELDS, repeat: "weekly", time, days: week };
    }
    case "unknown":
      return null;
  }
}

/**
 * The time and the days of the week of cron expression `expr`, which runs
 * once a day at that time on those days, as the home reads it; null for
 * any other. The days are as cron numbers them from Sunday as 0, in order.
 */
function dailyTime(
  expr: string,
): { minute: number; hour: number; week: number[] } | null {
  const fields = expr.trim().split(/\s+/);
  if (fields.length !== 5 || fields[2] !== "*" || fields[3] !== "*") {
    return null;
  }
  const minutes = cronValues(fields[0], 0, 59);
  const hours = cronValues(fields[1], 0, 23);
  const weekdays = cronValues(fields[4], 0, 7);
  if (minutes?.length !== 1 || hours?.length !== 1 || !weekdays) return null;
  // Sunday is 0 and 7.
  const week = [...new Set(weekdays.map((day) => day % 7))];
  return {
    minute: minutes[0],
    hour: hours[0],
    week: week.sort((a, b) => a - b),
  };
}
