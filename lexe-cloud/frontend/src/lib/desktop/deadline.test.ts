import { describe, expect, it } from "vitest";
import { date, time } from "../format";
import { SOON_SECS, sleepNotice } from "./deadline";

describe("the notice of a deadline to sleep", () => {
  const sleepsAt = 1_800_000_000;

  it("says when, and that programs close, while it is far", () => {
    const notice = sleepNotice(sleepsAt, sleepsAt - SOON_SECS - 1);
    expect(notice).toEqual({
      text: `A newer release of lexe.cloud is out. Your desktop moves to it the next time it sleeps and wakes, and will be put to sleep for that on ${date(sleepsAt)} if it is still awake. Programs left open are closed then.`,
      soon: false,
    });
    expect(sleepNotice(sleepsAt, sleepsAt - 86_400)?.soon).toBe(false);
  });

  it("is an alert to save work within ten minutes of it", () => {
    const soon = {
      text: `Your desktop will be put to sleep at ${time(sleepsAt)} to move to a newer release of lexe.cloud. Save your work now. You can wake it again right after.`,
      soon: true,
    };
    expect(sleepNotice(sleepsAt, sleepsAt - SOON_SECS)).toEqual(soon);
    expect(sleepNotice(sleepsAt, sleepsAt - 1)).toEqual(soon);
    // Past it, until the fleet acts.
    expect(sleepNotice(sleepsAt, sleepsAt + 5)).toEqual(soon);
  });

  it("is nothing without a deadline", () => {
    expect(sleepNotice(undefined, sleepsAt)).toBeNull();
  });

  it("never names what the user needn't know", () => {
    for (const now of [sleepsAt - 86_400, sleepsAt]) {
      const text = sleepNotice(sleepsAt, now)!.text.toLowerCase();
      for (const word of ["tenant", "provision", "attest", "egress", "host"]) {
        expect(text).not.toContain(word);
      }
    }
  });
});
