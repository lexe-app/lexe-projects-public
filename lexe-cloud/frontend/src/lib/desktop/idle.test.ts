import { describe, expect, it } from "vitest";
import {
  countdown,
  IdleTimer,
  idleTimeout,
  MARGIN_MS,
  REPORT_MS,
} from "./idle";

const OPENED = 1_000_000;
const SECS = 1000;

describe("reporting input", () => {
  it("reports input at most once a keepalive, from the open", () => {
    const timer = new IdleTimer(OPENED);
    // The open counts as a report.
    expect(timer.input(OPENED + 10 * SECS)).toBe(false);
    expect(timer.due(OPENED + REPORT_MS - 1)).toBe(false);
    expect(timer.due(OPENED + REPORT_MS)).toBe(true);
    expect(timer.due(OPENED + REPORT_MS + 1)).toBe(false);

    // Input within a keepalive of that report waits for the next.
    const reported = OPENED + REPORT_MS;
    expect(timer.input(reported + 29 * SECS)).toBe(false);
    expect(timer.input(reported + 29.5 * SECS)).toBe(false);
    expect(timer.due(reported + REPORT_MS)).toBe(true);
  });

  it("reports the first input after a quiet stretch at once", () => {
    const timer = new IdleTimer(OPENED);
    expect(timer.input(OPENED + 10 * 60 * SECS)).toBe(true);
    expect(timer.due(OPENED + 11 * 60 * SECS)).toBe(false);
  });

  it("reports nothing without input", () => {
    const timer = new IdleTimer(OPENED);
    expect(timer.due(OPENED + 60 * 60 * SECS)).toBe(false);
  });
});

describe("warning of the sleep", () => {
  it("warns 2 minutes before the sleep, counted from the last report", () => {
    const timer = new IdleTimer(OPENED);
    const sleepsAt = OPENED + 900 * SECS - MARGIN_MS;
    const warnsAt = sleepsAt - 120 * SECS;
    expect(timer.warning(warnsAt - 1, 900)).toBeNull();
    expect(timer.warning(warnsAt, 900)).toBe(120 * SECS);
    expect(timer.warning(sleepsAt - 1, 900)).toBe(1);
    expect(timer.warning(sleepsAt, 900)).toBe(0);
    expect(timer.warning(sleepsAt + 60 * SECS, 900)).toBe(0);

    // Unreported input changes nothing yet; once reported, it does.
    timer.input(OPENED + 10 * SECS);
    expect(timer.warning(warnsAt, 900)).toBe(120 * SECS);
    timer.due(OPENED + REPORT_MS);
    expect(timer.warning(warnsAt, 900)).toBeNull();
    expect(timer.warning(warnsAt + REPORT_MS, 900)).toBe(120 * SECS);
  });

  it("warns for a quarter of a timeout under 8 minutes", () => {
    const timer = new IdleTimer(OPENED);
    const sleepsAt = OPENED + 60 * SECS - MARGIN_MS;
    expect(timer.warning(sleepsAt - 15 * SECS - 1, 60)).toBeNull();
    expect(timer.warning(sleepsAt - 15 * SECS, 60)).toBe(15 * SECS);
  });

  it("is dismissed by input, which reports at once, at any timeout", () => {
    // The shortest idle timeout, twice the relay's keepalive, and another.
    for (const timeoutSecs of [60, 900]) {
      const timer = new IdleTimer(OPENED);
      const sleepsAt = OPENED + timeoutSecs * SECS - MARGIN_MS;
      const warnFor = Math.min(120, timeoutSecs / 4) * SECS;
      const warned = sleepsAt - warnFor;
      expect(timer.warning(warned, timeoutSecs)).not.toBeNull();
      expect(timer.input(warned)).toBe(true);
      expect(timer.warning(warned, timeoutSecs)).toBeNull();
    }
  });

  it("never warns of a desktop that never sleeps idle", () => {
    const timer = new IdleTimer(OPENED);
    expect(timer.warning(OPENED + 24 * 60 * 60 * SECS, undefined)).toBeNull();
  });
});

describe("saying it", () => {
  it("counts down in minutes and seconds", () => {
    expect(countdown(105 * SECS)).toBe("1:45");
    expect(countdown(120 * SECS)).toBe("2:00");
    expect(countdown(59 * SECS + 1)).toBe("1:00");
    expect(countdown(1)).toBe("0:01");
    expect(countdown(0)).toBe("0:00");
  });

  it("says the idle timeout in minutes, or else seconds", () => {
    expect(idleTimeout(900)).toBe("15 minutes");
    expect(idleTimeout(60)).toBe("1 minute");
    expect(idleTimeout(90)).toBe("90 seconds");
  });
});
