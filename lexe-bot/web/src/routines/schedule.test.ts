import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LOCAL_TZ } from "../lib/format";
import {
  cronWords,
  describeSchedule,
  makeSchedule,
  type Repeat,
  scheduleFields,
  scheduleLine,
  weekOrder,
} from "./schedule";

const form = { date: "2026-11-14", time: "09:05", days: [], expr: "" };
const once = { ...form, repeat: "once" } as const;
const daily = { ...form, repeat: "daily" } as const;
const weekdays = { ...form, repeat: "weekdays" } as const;
const weekly = { ...form, repeat: "weekly", days: [1, 4] } as const;
const cron = { ...form, repeat: "cron" } as const;

describe("makeSchedule", () => {
  it("makes a time for once", () => {
    const at = new Date("2026-11-14T09:05").getTime();
    expect(makeSchedule(once)).toEqual({ kind: "at", at });
    expect(makeSchedule({ ...once, date: "" })).toBeNull();
  });

  it("makes a cron for every day and weekdays, in this zone", () => {
    expect(makeSchedule(daily)).toEqual({
      kind: "cron",
      expr: "5 9 * * *",
      tz: LOCAL_TZ,
    });
    expect(makeSchedule(weekdays)).toMatchObject({
      expr: "5 9 * * 1-5",
    });
    expect(makeSchedule({ ...daily, time: "" })).toBeNull();
  });

  it("makes a cron for some days of the week, at least one", () => {
    expect(makeSchedule({ ...weekly, days: [4, 1] })).toEqual({
      kind: "cron",
      expr: "5 9 * * 1,4",
      tz: LOCAL_TZ,
    });
    expect(makeSchedule({ ...weekly, days: [0] })).toMatchObject({
      expr: "5 9 * * 0",
    });
    expect(makeSchedule({ ...weekly, days: [] })).toBeNull();
  });

  it("takes any cron as typed", () => {
    expect(makeSchedule({ ...cron, expr: " */15 * * * * " })).toEqual({
      kind: "cron",
      expr: "*/15 * * * *",
      tz: LOCAL_TZ,
    });
    expect(makeSchedule(cron)).toBeNull();
  });
});

describe("scheduleFields", () => {
  it("shows the schedules the form makes as it made them", () => {
    const march = { ...once, date: "2026-03-05" };
    for (const fields of [once, march, daily, weekdays, weekly]) {
      const schedule = makeSchedule(fields)!;
      expect(scheduleFields(schedule)).toEqual({
        ...fields,
        date: fields.repeat === "once" ? fields.date : "",
      });
    }
    const any = makeSchedule({ ...cron, expr: "*/15 * * * *" })!;
    expect(scheduleFields(any)).toMatchObject({
      repeat: "cron",
      expr: "*/15 * * * *",
    });
  });

  it("picks the choice that writes a cron, or else shows it as typed", () => {
    for (const [expr, repeat, time, days] of FORM_CHOICES) {
      const schedule = { kind: "cron", expr, tz: LOCAL_TZ } as const;
      const fields = { repeat, time, days };
      const shown = repeat === "cron" ? { repeat, expr } : fields;
      expect(scheduleFields(schedule), expr).toMatchObject(shown);
    }
  });

  it("can't show one in another zone, or of a kind it doesn't know", () => {
    const elsewhere = {
      kind: "cron",
      expr: "5 9 * * *",
      tz: "Etc/GMT+12",
    } as const;
    expect(scheduleFields(elsewhere)).toBeNull();
    expect(scheduleFields({ kind: "unknown" })).toBeNull();
  });
});

/**
 * Cron expressions, and the choice of the form that shows each, with its
 * time and days. The app's routines_test.dart has the same rows.
 */
const FORM_CHOICES: [string, Repeat, string | null, number[]][] = [
  ["30 18 * * *", "daily", "18:30", []],
  ["5 9 * * 0-6", "daily", "09:05", []],
  ["5 9 * * 0-7", "daily", "09:05", []],
  ["0 18 * * 1-5", "weekdays", "18:00", []],
  ["0 18 * * 5,4,3,2,1", "weekdays", "18:00", []],
  ["0 10 * * 1", "weekly", "10:00", [1]],
  ["0 10 * * 7", "weekly", "10:00", [0]],
  ["0 10 * * 4,1", "weekly", "10:00", [1, 4]],
  ["0 10 * * 6-7", "weekly", "10:00", [0, 6]],
  ["0 10 * * 1-3", "weekly", "10:00", [1, 2, 3]],
  ["0 10 * * */2", "weekly", "10:00", [0, 2, 4, 6]],
  ["0 10 1 * *", "cron", null, []],
  ["0 10 1 * 1", "cron", null, []],
  ["0 10 * 1 1", "cron", null, []],
  ["0 10,18 * * 1", "cron", null, []],
  ["15 * * * *", "cron", null, []],
  ["*/15 * * * *", "cron", null, []],
  ["0 10 * * MON", "cron", null, []],
];

describe("weekOrder", () => {
  const locale = (language: string) => vi.stubGlobal("navigator", { language });
  afterEach(() => vi.unstubAllGlobals());

  it("starts the week where the browser's language does", () => {
    locale("en-GB");
    expect(weekOrder()).toEqual([1, 2, 3, 4, 5, 6, 0]);
    locale("en-US");
    expect(weekOrder()).toEqual([0, 1, 2, 3, 4, 5, 6]);
  });
});

/**
 * Cron expressions and their words in en-GB, or null for a custom one. The
 * app's routines_test.dart has the same rows.
 */
const CRON_WORDS: [string, string | null][] = [
  ["30 18 * * *", "Every day at 18:30"],
  ["5 9 * * *", "Every day at 09:05"],
  ["0 10 * * 0-6", "Every day at 10:00"],
  ["0 18 * * 1-5", "Weekdays at 18:00"],
  ["0 18 * * 1,2,3,4,5", "Weekdays at 18:00"],
  ["0 10 * * 1", "Every Monday at 10:00"],
  ["0 10 * * 7", "Every Sunday at 10:00"],
  ["0 10 * * 1,4", "Every Monday and Thursday at 10:00"],
  ["0 10 * * 0,3,5", "Every Wednesday, Friday and Sunday at 10:00"],
  ["0 10 * * 0,6", "Weekends at 10:00"],
  ["0 10 * * 6,0", "Weekends at 10:00"],
  ["0 10 * * 6-7", "Weekends at 10:00"],
  ["0 10 1 * *", "Monthly on the 1st at 10:00"],
  ["0 10 22 * *", "Monthly on the 22nd at 10:00"],
  ["0 10 13 * *", "Monthly on the 13th at 10:00"],
  ["0 * * * *", "Every hour"],
  ["15 * * * *", "Every hour at :15"],
  ["0 */2 * * *", "Every 2 hours"],
  ["30 */6 * * *", "Every 6 hours at :30"],
  ["*/15 * * * *", "Every 15 minutes"],
  ["0,20,40 * * * *", "Every 20 minutes"],
  ["*/7 * * * *", null],
  ["0 */5 * * *", null],
  ["* * * * *", null],
  ["0 10,18 * * *", null],
  ["0 10 1 * 1", null],
  ["0 10 * 1 *", null],
  ["0 10 1-2 * *", null],
  ["0 25 * * *", null],
  ["0 10 * * MON", null],
  ["0 10 * *", null],
];

describe("describeSchedule", () => {
  const locale = (language: string) => vi.stubGlobal("navigator", { language });
  beforeEach(() => locale("en-GB"));
  afterEach(() => vi.unstubAllGlobals());

  it("puts each cron in words, or none", () => {
    for (const [expr, words] of CRON_WORDS) {
      expect(cronWords(expr), expr).toBe(words);
    }
  });

  it("reads the schedules the form makes", () => {
    const daily = { kind: "cron", expr: "5 9 * * *", tz: LOCAL_TZ } as const;
    expect(describeSchedule(daily)).toEqual({
      words: "Every day at 09:05",
      code: null,
      zone: "",
    });
    expect(describeSchedule({ ...daily, expr: "0 18 * * 1-5" }).words).toBe(
      "Weekdays at 18:00",
    );
  });

  it("writes the time as this browser's locale does", () => {
    const words = () => cronWords("5 9 * * 1,2");
    expect(words()).toBe("Every Monday and Tuesday at 09:05");
    locale("de-DE");
    expect(words()).toBe("Every Monday and Tuesday at 09:05");
    locale("en-US");
    expect(words()).toMatch(/^Every Monday and Tuesday at 9:05\sAM$/);
  });

  it("writes the time as Intl's default where the browser's is no tag", () => {
    for (const language of ["", "en_US"]) {
      locale(language);
      expect(cronWords("5 9 * * *"), language).toMatch(/^Every day at .*9:05/);
    }
  });

  it("names another zone, and shows a custom cron as code", () => {
    const cron = {
      kind: "cron",
      expr: "*/7 * * * *",
      tz: "Asia/Tokyo",
    } as const;
    const text = describeSchedule(cron);
    expect(text).toEqual({
      words: "Custom schedule",
      code: "*/7 * * * *",
      zone: " (Asia/Tokyo)",
    });
    expect(scheduleLine(text)).toBe("Custom schedule */7 * * * * (Asia/Tokyo)");
  });

  it("reads a one-off with its day, even today", () => {
    locale("en-US");
    const today = new Date();
    today.setHours(13, 32, 0, 0);
    const day = today.toLocaleDateString("en-US", {
      month: "short",
      day: "numeric",
    });
    const once = describeSchedule({ kind: "at", at: today.getTime() });
    expect(once).toMatchObject({ code: null, zone: "" });
    expect(once.words).toMatch(new RegExp(`^Once, ${day}, 1:32\\sPM$`));
  });

  it("reads a one-off with its year in another year", () => {
    locale("en-US");
    const year = new Date().getFullYear() + 1;
    const at = new Date(year, 0, 5, 9, 0).getTime();
    expect(describeSchedule({ kind: "at", at }).words).toMatch(
      new RegExp(`^Once, Jan 5, ${year}, 9:00\\sAM$`),
    );
  });

  it("says when it can't read one", () => {
    expect(describeSchedule({ kind: "unknown" }).words).toBe(
      "On a schedule this app can't show",
    );
  });
});
