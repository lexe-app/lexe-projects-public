import { describe, expect, it } from "vitest";
import { day, expiryNotice } from "./expiry";

/** 2026-11-26T12:00:00Z, and so on. */
const NOV_26 = 1_795_694_400;
const DEC_26 = NOV_26 + 30 * 86_400;
const JAN_2 = DEC_26 + 7 * 86_400;
const UTC = { locale: "en-GB", timeZone: "UTC" };

describe("disk expiry", () => {
  it("says when the disk is deleted unless credit is added", () => {
    const due = {
      kind: "due",
      ran_out_at: NOV_26,
      deletes_at: DEC_26,
    } as const;
    expect(expiryNotice(due, NOV_26, UTC)).toBe(
      "Your credit ran out on 26 November. Your desktop's disk and everything on it will be deleted on 26 December unless you add credit first.",
    );
  });

  it("says when the disk was deleted", () => {
    const deleted = {
      kind: "deleted",
      ran_out_at: NOV_26,
      deleted_at: DEC_26,
      days: 30,
    } as const;
    expect(expiryNotice(deleted, DEC_26, UTC)).toBe(
      "Your desktop's disk was deleted on 26 December, 30 days after your credit ran out. Your account and its history are kept. Your desktop will start empty the next time you open it.",
    );
    expect(expiryNotice({ ...deleted, days: 1 }, DEC_26, UTC)).toContain(
      ", 1 day after",
    );
  });

  it("writes days in the user's time zone, with a year unless it is now's", () => {
    expect(day(NOV_26, NOV_26, UTC)).toBe("26 November");
    // Noon in UTC is the next day in Kiritimati, at UTC+14.
    const kiritimati = { ...UTC, timeZone: "Pacific/Kiritimati" };
    expect(day(NOV_26, NOV_26, kiritimati)).toBe("27 November");
    expect(day(NOV_26, JAN_2, UTC)).toBe("26 November 2026");
    expect(day(JAN_2, NOV_26, { locale: "en-US", timeZone: "UTC" })).toBe(
      "January 2, 2027",
    );
  });
});
