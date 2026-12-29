import { afterEach, describe, expect, it, vi } from "vitest";
import {
  day,
  dayAndTime,
  dayWithYear,
  multiplier,
  relativePrice,
  time,
  timed,
  waited,
  weekdayAndTime,
  when,
} from "./format";

describe("dates and times", () => {
  const locale = (language: string) => vi.stubGlobal("navigator", { language });
  afterEach(() => vi.unstubAllGlobals());
  // Nov 12, 2026, 9:14 AM local time, seen the next day and the next year.
  const at = new Date(2026, 10, 12, 9, 14).getTime();
  const now = new Date(2026, 10, 13, 12).getTime();
  const nextYear = new Date(2027, 0, 1).getTime();

  it("read as the browser's language writes them", () => {
    expect(when(at, now)).toMatch(/^Nov 12, 9:14\sAM$/);
    expect(when(at, at)).toMatch(/^9:14\sAM$/);
    expect(time(at)).toMatch(/^9:14\sAM$/);
    expect(day(at, { now })).toBe("Nov 12");
    expect(day(at, { now: nextYear })).toBe("Nov 12, 2026");

    locale("en-GB");
    expect(when(at, now)).toBe("12 Nov, 9:14");
    expect(time(at)).toBe("9:14");
    expect(day(at, { now })).toBe("12 Nov");
    expect(day(at, { now: nextYear })).toBe("12 Nov 2026");
  });

  it("name a day in a time zone, always with its year", () => {
    const late = Date.UTC(2026, 2, 2, 23);
    expect(dayWithYear(late, "UTC")).toBe("Mar 2, 2026");
    expect(dayWithYear(late, "Asia/Tokyo")).toBe("Mar 3, 2026");
    locale("en-GB");
    expect(dayWithYear(late, "UTC")).toBe("2 Mar 2026");
  });

  it("join a day and a time as the browser's language does", () => {
    expect(dayAndTime(at, { now })).toMatch(/^Nov 12, 9:14\sAM$/);
    expect(dayAndTime(at, { now: nextYear })).toMatch(
      /^Nov 12, 2026, 9:14\sAM$/,
    );
    // Vietnamese puts the time first.
    locale("vi");
    expect(dayAndTime(at, { now })).toBe("9:14 12 thg 11");
    expect(dayAndTime(at, { now: nextYear })).toBe("9:14 12 thg 11, 2026");
  });

  it("read in another time zone, if the browser knows it", () => {
    const evening = Date.UTC(2026, 11, 16, 19, 4);
    expect(weekdayAndTime(evening, "America/Chicago")).toMatch(
      /^Wednesday, 1:04\sPM$/,
    );
    locale("en-GB");
    expect(weekdayAndTime(evening, "Asia/Tokyo")).toBe("Thursday, 4:04");
    expect(weekdayAndTime(evening, "Mars/Base")).toBeNull();
  });

  it("read as Intl's default where the browser's language is no tag", () => {
    for (const language of ["", "en_US"]) {
      locale(language);
      expect(when(at, now), language).toMatch(/9:14/);
      expect(time(at), language).toMatch(/9:14/);
      expect(day(at, { now }), language).toMatch(/12/);
      expect(dayAndTime(at, { now }), language).toMatch(/12.*9:14/);
    }
  });
});

describe("timed", () => {
  it("writes its time as the time of day, if it has one", () => {
    const at = new Date(2026, 10, 12, 16).getTime();
    const words = { before: "Back at ", at, after: "." };
    expect(timed(words)).toBe(`Back at ${time(at)}.`);
    expect(timed({ ...words, at: null })).toBe("Back at .");
  });
});

describe("multiplier", () => {
  it("rounds to one decimal, and from 10 up to a whole number", () => {
    expect(multiplier(1)).toBe("1x");
    expect(multiplier(3.449)).toBe("3.4x");
    expect(multiplier(3.45)).toBe("3.5x");
    expect(multiplier(9.96)).toBe("10x");
    expect(multiplier(12.4)).toBe("12x");
  });
});

describe("relativePrice", () => {
  it("is the multiplier of the price", () => {
    expect(relativePrice(3.43)).toBe("3.4x the price");
    expect(relativePrice(1.05)).toBe("1.1x the price");
  });

  it("is Cheapest where the multiplier is 1x", () => {
    expect(relativePrice(1)).toBe("Cheapest");
    expect(relativePrice(1.04)).toBe("Cheapest");
  });
});

describe("waited", () => {
  const at = (s: number) => waited(1_000, 1_000 + s * 1_000);

  it("shows nothing under 5 s", () => {
    expect(at(0)).toBeNull();
    expect(at(4.999)).toBeNull();
  });

  it("counts seconds, then minutes, then hours", () => {
    expect(at(5)).toBe("5 s");
    expect(at(59)).toBe("59 s");
    expect(at(60)).toBe("1 min");
    expect(at(65)).toBe("1 min 5 s");
    expect(at(3_599)).toBe("59 min 59 s");
    expect(at(3_600)).toBe("1 h");
    expect(at(3_600 + 3 * 60 + 59)).toBe("1 h 3 min");
  });
});
