// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { asksFirst, routineState, stateLine, switchLabel } from "./state";

describe("a routine of the cloud home, on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  /** The fake, with an enabled routine on Cloud. */
  async function start(scenario: FakeScenario) {
    const fake = await startFake(scenario);
    const { views, dispatch } = fake;
    await until(() => expect(views.settings).not.toBeNull());
    const cloud = views.homes.find((home) => home.kind === "cloud")!;
    dispatch({
      kind: "save_routine",
      id: null,
      home: cloud.id,
      schedule: { kind: "cron", expr: "0 9 * * *", tz: "UTC" },
      prompt: "Water the plants",
      name: null,
      posts: { kind: "fresh" },
      enabled: true,
      auto: false,
    });
    await until(() => expect(views.routines).toHaveLength(1));
    return fake;
  }

  it("waits for a device while the key isn't left", {
    timeout: 30_000,
  }, async () => {
    const { views } = await start("deposit_failed");
    await until(() => expect(views.routines[0].waits_for_device).toBe(true));
    expect(routineState(views.routines[0])).toEqual({ kind: "waits" });
  });

  it("runs by hand, and once it is off, tries it", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch } = await start("signed_in");
    expect(switchLabel(views.routines[0])).toBe("On");
    const routine = views.routines[0];
    const chats = views.chats.length;
    dispatch({ kind: "run_routine", id: routine.id });
    await until(() => expect(views.routines[0].last_run).not.toBeNull());
    expect(stateLine(routineState(views.routines[0]), "Cloud")).toMatch(
      /^Last ran /,
    );
    await until(() => expect(views.chats).toHaveLength(chats + 1));

    dispatch({ kind: "save_routine", ...routine, enabled: false });
    await until(() => expect(views.routines[0].enabled).toBe(false));
    expect(switchLabel(views.routines[0])).toBe("Off");
    // A try runs in a new chat, as a run does, but counts as no run.
    const { last_run } = views.routines[0];
    const { toasts } = await import("../ui/toast.svelte");
    dispatch({ kind: "run_routine", id: routine.id });
    await until(() => expect(views.chats).toHaveLength(chats + 2));
    await until(() => expect(views.routines[0].running).toBe(false));
    expect(views.routines[0].last_run).toBe(last_run);
    expect(toasts.map((toast) => toast.message)).toEqual([]);
  });
});

describe("what a routine really did, on the fake", () => {
  beforeEach(() => vi.resetModules());

  /** Each routine's line, by its prompt, and the views. */
  async function lines(scenario: FakeScenario) {
    const { views } = await startFake(scenario);
    await vi.waitFor(
      () => {
        expect(views.settings).not.toBeNull();
        expect(views.routines.length).toBeGreaterThan(0);
      },
      { timeout: 10_000 },
    );
    const read = Object.fromEntries(
      views.routines.map((r) => [
        r.prompt,
        stateLine(routineState(r), "Cloud"),
      ]),
    );
    return { views, read };
  }

  it("says a routine waits for you", { timeout: 30_000 }, async () => {
    const { views, read } = await lines("routine_waits");
    expect(read["What's the date today?"]).toMatch(/^Waiting for you since /);
    // It posts to a new chat each run: the line links to the run's.
    const [routine] = views.routines;
    expect(routine.posts).toEqual({ kind: "fresh" });
    const waiting = views.chats.find((c) => c.run === "waiting_approval");
    expect(routineState(routine)).toMatchObject({
      kind: "waiting",
      chat: waiting?.id,
    });
    // It ran once, so the page says nothing of approvals: its line says
    // its run waits.
    expect(asksFirst(views.settings, views.routines)).toBe(false);
  });

  it("says what becomes of missed routines", { timeout: 30_000 }, async () => {
    const { views, read } = await lines("routine_missed");
    // The one that's on runs once the cloud home wakes.
    expect(read["Water the plants"]).not.toMatch(/^Missed/);
    expect(read["Call Mom"]).toMatch(/^Missed .+\. The routine won't run\.$/);
    // The only one that's on goes ahead without asking.
    expect(asksFirst(views.settings, views.routines)).toBe(false);
  });
});
