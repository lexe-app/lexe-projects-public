// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";
import { confirmsName, removing } from "./homes";

describe("removing a machine home on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  async function start(scenario: "signed_in" | "delete_fails") {
    const fake = await startFake(scenario);
    await until(() => expect(fake.views.homes).toHaveLength(2));
    const find = (name: string) =>
      fake.views.homes.find((home) => home.name === name);
    return { ...fake, find };
  }

  it("is offered for a machine home only", { timeout: 30_000 }, async () => {
    const { find } = await start("signed_in");
    expect(find("Cloud")?.deletion).toBeNull();
    expect(find("Work laptop")?.deletion?.warning).toBeTruthy();
  });

  it("removes it, and new chats go elsewhere", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, find } = await start("signed_in");
    const laptop = find("Work laptop")!;
    dispatch({ kind: "select_home", home: laptop.id });
    await until(() => expect(find("Work laptop")?.selected).toBe(true));

    expect(confirmsName("Work laptop", laptop)).toBe(true);
    dispatch({ kind: "delete_home", home: laptop.id, name: "Work laptop" });
    await until(() => expect(removing(find("Work laptop")!)).toBe(true));
    await until(() => expect(find("Work laptop")).toBeUndefined());
    expect(views.homes.map((home) => home.name)).toEqual(["Cloud"]);
    expect(find("Cloud")?.selected).toBe(true);
  });

  it("says why it failed, and tries again", { timeout: 30_000 }, async () => {
    const { dispatch, find } = await start("delete_fails");
    const laptop = find("Work laptop")!;
    const remove = () =>
      dispatch({ kind: "delete_home", home: laptop.id, name: "Work laptop" });

    remove();
    await until(() =>
      expect(find("Work laptop")?.deletion?.state?.kind).toBe("failed"),
    );
    const state = find("Work laptop")?.deletion?.state;
    expect(state?.kind === "failed" && state.error.message).toBeTruthy();
    expect(removing(find("Work laptop")!)).toBe(false);

    remove();
    await until(() => expect(removing(find("Work laptop")!)).toBe(true));
    await until(() =>
      expect(find("Work laptop")?.deletion?.state?.kind).toBe("failed"),
    );
  });

  it("refuses a name that isn't the home's", { timeout: 30_000 }, async () => {
    const { dispatch, find } = await start("signed_in");
    const laptop = find("Work laptop")!;
    vi.spyOn(console, "error").mockImplementation(() => {});
    dispatch({ kind: "delete_home", home: laptop.id, name: "Laptop" });
    await new Promise((resolve) => setTimeout(resolve, 300));
    expect(find("Work laptop")?.deletion?.state).toBeNull();
  });
});
