// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatSummary, Client, RunView } from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import UpdateNotice from "./UpdateNotice.svelte";

const confirmDialog = vi.hoisted(() =>
  vi.fn(
    async (_: {
      title: string;
      body?: string;
      confirmLabel: string;
      danger?: boolean;
    }) => true,
  ),
);
vi.mock("../ui/confirm", () => ({ confirmDialog }));

const sent: Record<string, unknown>[] = [];
connect({
  subscribe() {},
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);
beforeEach(() => {
  sent.length = 0;
  views.chats = [];
  confirmDialog.mockClear();
});

const update = { release: "0.1.1-8f3c2a91d5e7", restarting: false };
const RESTART = { kind: "update_lexebot", home: "h" };
const CONFIRM = {
  title: "Restart to update?",
  body: "A chat is running on this computer. Restarting stops the chat.",
  confirmLabel: "Restart",
  danger: false,
};

/** A chat on `home`, its turn at `run`. */
function chat(home: string, run: RunView): ChatSummary {
  return {
    id: `${home}-${run}`,
    home,
    title: "A chat",
    updated_at: 0,
    run,
    pending: false,
    held: true,
    unread: false,
    bot: null,
    level: null,
  };
}

describe("a machine home's ready update", () => {
  it("says what restarting does, and restarts the home at once", () => {
    const { lines, click } = render(UpdateNotice, { home: "h", update });
    expect(lines()).toEqual([
      "Update ready",
      "lexebot 0.1.1-8f3c2a91d5e7 is downloaded. Restarting takes a few " +
        "seconds.",
    ]);

    click("Restart to update");
    expect(confirmDialog).not.toHaveBeenCalled();
    expect(sent).toEqual([RESTART]);
  });

  it("fits the sidebar with its title alone", () => {
    const { lines, click } = render(UpdateNotice, {
      home: "h",
      update,
      compact: true,
    });
    expect(lines()).toEqual(["Update ready"]);
    click("Restart to update");
    expect(sent).toEqual([RESTART]);
  });

  it("asks first while a chat of the home runs", async () => {
    for (const run of ["thinking", "tool", "waiting_approval"] as const) {
      sent.length = 0;
      confirmDialog.mockClear();
      views.chats = [chat("h", run)];
      const { click } = render(UpdateNotice, { home: "h", update });
      click("Restart to update");
      expect(confirmDialog).toHaveBeenCalledWith(CONFIRM);
      await vi.waitFor(() => expect(sent).toEqual([RESTART]));
    }
  });

  it("asks nothing of chats that don't run on the home", () => {
    views.chats = [
      chat("h", "idle"),
      chat("h", "queued"),
      chat("other", "thinking"),
    ];
    const { click } = render(UpdateNotice, { home: "h", update });
    click("Restart to update");
    expect(confirmDialog).not.toHaveBeenCalled();
    expect(sent).toEqual([RESTART]);
  });

  it("sends nothing when the user cancels", async () => {
    confirmDialog.mockResolvedValueOnce(false);
    views.chats = [chat("h", "tool")];
    const { click } = render(UpdateNotice, { home: "h", update });
    click("Restart to update");
    await confirmDialog.mock.results[0].value;
    expect(sent).toEqual([]);
  });

  it("shows it restarting, and can't be pressed again", () => {
    const restarting = { ...update, restarting: true };
    const { target, control, click } = render(UpdateNotice, {
      home: "h",
      update: restarting,
    });
    const button = control("Restarting");
    expect(button.querySelector(".spinner")).not.toBeNull();
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(target.textContent).not.toContain("Restart to update");
    click("Restarting");
    expect(confirmDialog).not.toHaveBeenCalled();
    expect(sent).toEqual([]);
  });
});
