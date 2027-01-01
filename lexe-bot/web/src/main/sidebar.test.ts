import { describe, expect, it } from "vitest";
import type {
  ChatSummary,
  HomeState,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { creditsView } from "../test/credits";
import { chatsMark, homeMark } from "./sidebar";

describe("the chats' mark", () => {
  const chat = (
    run: ChatSummary["run"],
    { unread = false, pending = false } = {},
  ) => ({ run, unread, pending });
  const waiting = chat("waiting_approval");
  const replied = chat("idle", { unread: true });
  const working = chat("thinking");

  it("says the most pressing: waiting, then a new reply, then working", () => {
    expect(chatsMark([working, replied, waiting])).toEqual({
      kind: "you",
      words: "Waiting for you",
    });
    expect(chatsMark([working, replied])).toEqual({
      kind: "new",
      words: "New reply",
    });
    expect(chatsMark([chat("idle"), working])).toEqual({
      kind: "busy",
      words: "Working",
    });
  });

  it("is none with nothing to say, or a chat that waits for its home", () => {
    expect(chatsMark([])).toBeNull();
    expect(chatsMark([chat("idle")])).toBeNull();
    expect(chatsMark([chat("queued", { pending: true })])).toBeNull();
  });
});

describe("a home's mark", () => {
  const home = (
    state: HomeState,
    kind: HomeView["kind"] = "cloud",
    rest: Partial<HomeView> = {},
  ) =>
    ({
      id: "h",
      name: "Home",
      kind,
      state,
      disk: null,
      deletion: null,
      update: null,
      ...rest,
    }) as HomeView;
  const mark = (view: HomeView, failure: string | null = null) => {
    const { kind, words } = homeMark(view, creditsView(null), failure);
    return [kind, words];
  };
  const online: HomeState = { kind: "online", computer: "ready" };
  const error = { kind: "network", message: "No route" } as const;

  it("says a state that asks nothing of the user", () => {
    expect(mark(home(online))).toEqual(["online", "Online"]);
    expect(mark(home({ kind: "asleep" }))).toEqual(["off", "Asleep"]);
    expect(mark(home({ kind: "offline" }, "machine"))).toEqual([
      "off",
      "Offline",
    ]);
  });

  it("says work under way", () => {
    expect(mark(home({ kind: "waking", step: "placing" }))).toEqual([
      "busy",
      "Waking",
    ]);
    expect(mark(home({ kind: "connecting" }))).toEqual(["busy", "Connecting"]);
    expect(mark(home({ kind: "online", computer: "starting" }))).toEqual([
      "busy",
      "Starting",
    ]);
    const pairing = { kind: "checking" } as const;
    expect(mark(home({ kind: "unpaired", pairing }, "machine"))).toEqual([
      "busy",
      "Not paired",
    ]);
  });

  it("says what the home asks, after its state if that is another", () => {
    const pairing = { kind: "needs_code", error: null } as const;
    expect(mark(home({ kind: "unpaired", pairing }, "machine"))).toEqual([
      "asks",
      "Not paired",
    ]);
    const update = { release: "1.2.3", restarting: false };
    expect(mark(home(online, "machine", { update }))).toEqual([
      "asks",
      "Online, Update ready",
    ]);
    const disk = {
      warning: { title: "Disk almost full" },
    } as unknown as HomeView["disk"];
    expect(mark(home(online, "cloud", { disk }))).toEqual([
      "warn",
      "Online, Disk almost full",
    ]);
  });

  it("says what went wrong, over anything else", () => {
    expect(mark(home({ kind: "unreachable", error }))).toEqual([
      "bad",
      "Can't reach",
    ]);
    expect(mark(home({ kind: "failed", error }))).toEqual(["bad", "Failed"]);
    expect(mark(home({ kind: "online", computer: "failed" }))).toEqual([
      "bad",
      "Computer failed",
    ]);
    expect(mark(home(online), "Cloud's server failed a check")).toEqual([
      "bad",
      "Online, Cloud's server failed a check",
    ]);
  });
});
