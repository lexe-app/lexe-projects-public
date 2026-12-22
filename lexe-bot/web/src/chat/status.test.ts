// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  Block,
  ChatView,
  HomeView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { NO_BLOCKS } from "../lib/blocks";
import { views } from "../lib/views.svelte";
import { creditsView } from "../test/credits";
import { sizeMessageList } from "../test/list";
import { render } from "../test/mount.svelte";
import ChatPage from "./ChatPage.svelte";
import { chatMarker } from "./run";

/** The row's words while the model is quiet. */
const QUIET =
  "Still waiting for the model… It can stay silent for minutes. " +
  "Stop to try again or pick another model.";

const online: HomeView = {
  id: "h",
  name: "Cloud",
  kind: "cloud",
  state: { kind: "online", computer: "ready" },
  selected: true,
  disk: null,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connectors: [],
  connect: { can: null, flow: null, listed: null },
  files: {
    folder: null,
    file: null,
    changes_files: false,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
};

const thinking: ChatView = {
  id: "c",
  home: "h",
  title: "Notes",
  model: null,
  run: "thinking",
  model_quiet: false,
  cost: null,
  waiting_since: null,
  pending: false,
  held: true,
  browser: false,
  bot: null,
};

/** The answer so far, still streaming. */
const streaming: Block = {
  key: "a",
  at: null,
  content: {
    kind: "assistant",
    node: "a",
    markdown: [
      { kind: "paragraph", inlines: [{ kind: "text", text: "So far" }] },
    ],
    streaming: true,
    model: "",
    branches: null,
  },
};

const words = (e: Element | null) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

sizeMessageList();

afterEach(() => {
  vi.useRealTimers();
  views.chat = null;
  views.blocks = NO_BLOCKS;
  views.session = null;
});

/**
 * A thinking chat's page on `home`, after `blocks`: its run row, and a chat
 * setter.
 */
function show(blocks: Block[] = [], home = online) {
  views.homes = [home];
  views.credits = creditsView(null);
  views.chat = thinking;
  views.blocks = { chat: thinking.id, items: blocks };
  const { target } = render(ChatPage, { routed: thinking.id });
  const row = () => target.querySelector(".run");
  const setChat = (change: Partial<ChatView>) => {
    views.chat = { ...thinking, ...change };
    flushSync();
  };
  return { row, setChat };
}

describe("the row of what the agent is doing", () => {
  it("says the model is quiet in Thinking's place, until it isn't", () => {
    const { row, setChat } = show();
    expect(words(row())).toBe("Thinking…");

    setChat({ model_quiet: true });
    expect(words(row())).toBe(QUIET);
    expect(row()?.querySelector(".spinner")).not.toBeNull();

    setChat({ model_quiet: false });
    expect(words(row())).toBe("Thinking…");
  });

  it("counts how long the wait has run, after 5 s", () => {
    vi.useFakeTimers({ now: 100_000 });
    const { row, setChat } = show();
    const wait = (ms: number) => {
      vi.advanceTimersByTime(ms);
      flushSync();
    };
    const waiting_since = 96_000;
    setChat({ waiting_since });
    expect(words(row())).toBe("Thinking…");

    wait(1_000);
    expect(words(row())).toBe("Thinking · 5 s");
    wait(60_000);
    expect(words(row())).toBe("Thinking · 1 min 5 s");

    setChat({ run: "tool", waiting_since });
    expect(words(row())).toBe("Working · 1 min 5 s");
    setChat({ model_quiet: true, waiting_since });
    expect(words(row())).toMatch(/^Still waiting for the model · 1 min 5 s /);
  });

  it("says what the running request has cost, once it has a figure", () => {
    vi.useFakeTimers({ now: 100_000 });
    const { row, setChat } = show();
    const cost = {
      credits: "89 credits",
      searches: 1,
      search_credits: "75",
      model_credits: "14",
    };
    const waiting_since = 96_000;
    setChat({ run: "tool", waiting_since });
    expect(words(row())).toBe("Working…");
    setChat({ run: "tool", waiting_since, cost });
    expect(words(row())).toBe("Working · about 89 credits");

    vi.advanceTimersByTime(1_000);
    flushSync();
    expect(words(row())).toBe("Working · 5 s · about 89 credits");
  });

  it("shows under an answer that went quiet", () => {
    const { row, setChat } = show([streaming]);
    // The answer as it streams says enough.
    expect(row()).toBeNull();

    setChat({ model_quiet: true });
    expect(words(row())).toBe(QUIET);
  });

  it("gives way to being offline", () => {
    const error = { kind: "network", message: "Out of reach." } as const;
    const offline = { kind: "offline", error } as const;
    views.session = {
      kind: "ready",
      account: { sync: { state: offline } },
    } as SessionView;
    const { row, setChat } = show();
    setChat({ model_quiet: true });
    expect(words(row())).toBe("Offline, retrying… Out of reach.");
  });
});

describe("a turn stopped while its home is out of reach", () => {
  it("says it stops when the home wakes, in the wake's place too", () => {
    const asleep: HomeView = { ...online, state: { kind: "asleep" } };
    const { row, setChat } = show([], asleep);
    setChat({ run: "stopping" });
    expect(words(row())).toBe("Stopping when Cloud wakes…");

    views.homes = [{ ...online, state: { kind: "waking", step: "placing" } }];
    flushSync();
    expect(words(row())).toMatch(/^Stopping when Cloud wakes… /);
  });
});

describe("a chat waiting on a home the client can't reach", () => {
  it("says so in Waiting's place, as a failed wake would, with no wake", () => {
    const message = "An account may have at most 32 sockets open at a time";
    const error = { kind: "rate_limited", message } as const;
    const away: HomeView = { ...online, state: { kind: "unreachable", error } };
    const { row, setChat } = show([], away);
    // Nor what the request has cost, as it waits.
    const cost = {
      credits: "89 credits",
      searches: 1,
      search_credits: "75",
      model_credits: "14",
    };
    setChat({ run: "idle", pending: true, cost });
    expect(words(row())).toBe(
      "Can't reach Cloud An account may have at most 32 sockets open at a " +
        "time. Trying again.",
    );
    expect(row()?.classList.contains("stuck")).toBe(true);
    expect(row()?.querySelector("button")).toBeNull();
  });
});

describe("a message waiting to be sent", () => {
  const pending: Block = {
    key: "p",
    at: null,
    content: {
      kind: "pending_send",
      text: "And the old ones?",
      attachments: [],
    },
  };
  const status = () => document.querySelector(".pending .status");

  it("says what it waits for, with a spinner only while something runs", () => {
    const { setChat } = show([pending], {
      ...online,
      state: { kind: "waking", step: "placing" },
    });
    setChat({ run: "idle", pending: true });
    expect(words(status())).toBe("Waiting for Cloud to wake");
    expect(status()?.querySelector(".spinner")).not.toBeNull();

    const error = { kind: "other", message: "No host started" } as const;
    views.homes = [{ ...online, state: { kind: "failed", error } }];
    flushSync();
    expect(words(status())).toBe("Waiting for Cloud");
    expect(status()?.querySelector(".spinner")).toBeNull();

    views.homes = [online];
    flushSync();
    expect(words(status())).toBe("Sending");
    expect(status()?.querySelector(".spinner")).not.toBeNull();
  });
});

describe("a new chat its home took while its computer starts", () => {
  // The log doesn't have the chat yet, and the home reports its run.
  const starting: HomeView = {
    ...online,
    state: { kind: "online", computer: "starting" },
  };

  it("says Thinking, not that it waits for its home", () => {
    const { row } = show([], starting);
    expect(words(row())).toBe("Thinking…");
  });

  it("shows nothing under the answer it streams", () => {
    const { row } = show([streaming], starting);
    expect(row()).toBeNull();
  });
});

describe("a message sent to a home heard from, before the home took it", () => {
  it("says Thinking, then that it waits for the home once the session ends", () => {
    const { row, setChat } = show();
    expect(words(row())).toBe("Thinking…");
    expect(chatMarker(thinking)).toBe("working");

    views.homes = [{ ...online, state: { kind: "connecting" } }];
    setChat({ run: "queued" });
    expect(words(row())).toBe("Waiting for Cloud…");
    expect(chatMarker({ ...thinking, run: "queued" })).toBe("pending");
  });
});
