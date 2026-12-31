// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { device } from "../lib/device.svelte";
import { render } from "../test/mount.svelte";
import NotifySetting from "./NotifySetting.svelte";

const BLOCKED =
  "Your browser blocks notifications from lexe.bot. Allow notifications for " +
  "this site in your browser's settings.";

/** The browser's notifications: what it answers when asked, and how often. */
const browser = {
  permission: "default" as NotificationPermission,
  answer: "granted" as NotificationPermission,
  asked: 0,
};

beforeEach(() => {
  browser.permission = "default";
  browser.asked = 0;
  vi.stubGlobal("Notification", {
    get permission() {
      return browser.permission;
    },
    requestPermission: async () => {
      browser.asked++;
      browser.permission = browser.answer;
      return browser.answer;
    },
  });
  device.setNotify(false);
});
afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

/** The setting, its box, and a click on it, once the browser answered. */
function show() {
  const shown = render(NotifySetting, {});
  const box = () => shown.target.querySelector<HTMLInputElement>("input")!;
  const click = async () => {
    box().click();
    await new Promise((resolve) => setTimeout(resolve));
    flushSync();
  };
  return { ...shown, box, click };
}

describe("the setting to notify of a turn's end", () => {
  it("asks the browser from the click, and is on once allowed", async () => {
    browser.answer = "granted";
    const { box, click, lines, text } = show();
    expect(text()).toBe(
      "Notify me when the agent finishes or needs my OK While lexe.bot is " +
        "open in a tab.",
    );
    expect(box().checked).toBe(false);

    await click();
    expect(browser.asked).toBe(1);
    expect(box().checked).toBe(true);
    expect(device.notify).toBe(true);
    expect(localStorage.getItem("lexe-bot:notify")).toBe("on");
    expect(lines()).toEqual([]);

    // Off asks nothing.
    await click();
    expect(browser.asked).toBe(1);
    expect(box().checked).toBe(false);
    expect(localStorage.getItem("lexe-bot:notify")).toBeNull();
  });

  it("keeps the request while the browser refuses, even on reopening", async () => {
    browser.answer = "denied";
    const { box, click, lines } = show();
    await click();
    expect(box().checked).toBe(true);
    expect(device.notify).toBe(true);
    expect(localStorage.getItem("lexe-bot:notify")).toBe("on");
    expect(lines()).toEqual([BLOCKED]);
    expect(box().getAttribute("aria-describedby")).toBe("notify-refused");

    const reopened = show();
    expect(reopened.lines()).toEqual([BLOCKED]);
    await reopened.click();
    expect(reopened.lines()).toEqual([]);
    expect(localStorage.getItem("lexe-bot:notify")).toBeNull();
  });

  it("clears the warning when the browser allows notifications", () => {
    device.setNotify(true);
    browser.permission = "denied";
    const { box, lines } = show();
    expect(box().checked).toBe(true);
    expect(lines()).toEqual([BLOCKED]);

    browser.permission = "granted";
    window.dispatchEvent(new Event("focus"));
    flushSync();
    expect(lines()).toEqual([]);
    expect(box().checked).toBe(true);
  });

  it("turns the request off when the permission prompt is dismissed", async () => {
    browser.answer = "default";
    const { box, click, lines } = show();
    await click();
    expect(box().checked).toBe(false);
    expect(lines()).toEqual([
      "Your browser didn't allow notifications. To try again, turn this " +
        "setting on.",
    ]);
  });
});
