// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";
import { canStop, chatMarker } from "./run";

describe("a routine's run waiting for you, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("marks its chat, with no Stop while its home sleeps", {
    timeout: 30_000,
  }, async () => {
    const { views } = await startFake("routine_waits");
    const waiting = () =>
      views.chats.find((chat) => chat.run === "waiting_approval");
    await vi.waitFor(() => expect(waiting()).toBeDefined(), {
      timeout: 10_000,
    });
    const chat = waiting()!;
    expect(chatMarker(chat)).toBe("you");
    const home = views.homes.find((h) => h.id === chat.home);
    expect(home?.state.kind).toBe("asleep");
    expect(canStop(chat, home)).toBe(false);
    // The others don't wait.
    const others = views.chats.filter((c) => c.id !== chat.id);
    expect(others.map(chatMarker)).toEqual(others.map(() => null));
  });
});
