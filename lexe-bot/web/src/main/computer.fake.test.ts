// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { routineState, stateLine } from "../routines/state";
import { startFake } from "../test/fake";
import {
  computerDeleted,
  headLine,
  homeStatus,
  newComputer,
  waitedFor,
} from "./homes";

describe("a cloud home's computer, deleted or new, on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  async function start(scenario: FakeScenario) {
    const fake = await startFake(scenario);
    await until(() => expect(fake.views.settings).not.toBeNull());
    const cloud = () => fake.views.homes.find((h) => h.kind === "cloud")!;
    return { ...fake, cloud };
  }

  it("comes back with the plan", { timeout: 30_000 }, async () => {
    const { views, dispatch, cloud } = await start("computer_deleted");
    expect(homeStatus(cloud(), null)).toMatchObject({
      label: "No computer",
      detail: "Gets a new computer with the plan",
      action: { kind: "credits" },
    });
    expect(computerDeleted(cloud())).toMatch(
      /^This home's computer was deleted on \w+ \d+(, \d{4})?\. A new one comes with the plan\./,
    );

    // In Settings, the sentence says what the detail would.
    expect(headLine(cloud(), null)).toBe("Cloud computer");

    // A chat queued for it waits for the new computer.
    expect(waitedFor(cloud())).toBe("Cloud's new computer");

    // So does a routine on it.
    dispatch({
      kind: "save_routine",
      id: null,
      home: cloud().id,
      schedule: { kind: "cron", expr: "0 9 * * *", tz: "UTC" },
      prompt: "Water the plants",
      name: null,
      chat: null,
      enabled: true,
      auto: false,
    });
    await until(() => expect(views.routines[0]?.waits_for_device).toBe(true));
    const state = routineState(views.routines[0], cloud());
    expect(stateLine(state, "Cloud")).toBe(
      "Waits for the home's new computer.",
    );
  });

  it("starts a new computer when used", { timeout: 30_000 }, async () => {
    const { dispatch, views, cloud } = await start("computer_deleted_active");
    expect(homeStatus(cloud(), views.credits)).toMatchObject({
      label: "No computer",
      detail: "Gets a new computer when you write",
      action: { kind: "wake", label: "Start now" },
    });
    expect(computerDeleted(cloud())).toMatch(
      /A new one starts when you next use it\. Your chats are kept; its files are not\.$/,
    );
    expect(headLine(cloud(), null)).toBe("Cloud computer");
    // Start now sends the wake, which makes the new computer.
    dispatch({ kind: "wake", home: cloud().id });
    await until(() => expect(cloud().state.kind).toBe("waking"));
  });

  it("says what a new computer lost", { timeout: 30_000 }, async () => {
    const { views, cloud } = await start("computer_new");
    expect(cloud().state.kind).toBe("asleep");
    expect(computerDeleted(cloud())).toBeNull();
    expect(headLine(cloud(), views.credits)).toBe(
      "Cloud computer · Wakes when you write",
    );
    expect(newComputer(cloud())).toMatch(
      /^This is a new computer\. Files from before \w+ \d+(, \d{4})? are gone\.$/,
    );
  });
});
