// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  BlockContent,
  Client,
  FolderRequestState,
} from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import FolderRequestCard from "./FolderRequestCard.svelte";

const sent: Record<string, unknown>[] = [];
const copied: string[] = [];
connect({
  subscribe() {},
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);
vi.mock("../ui/clipboard", () => ({
  copyWithToast: (text: string) => copied.push(text),
}));
afterEach(() => {
  sent.length = 0;
  copied.length = 0;
});

const COMMAND = "lexebot folders add ~/'My Docs' --read-only";
const KEYS =
  "This folder holds keys or logins, so anyone who reads the folder can act " +
  "as you.";

const request = (
  state: FolderRequestState = { kind: "asked" },
  warning: string | null = null,
): Extract<BlockContent, { kind: "folder_request" }> => ({
  kind: "folder_request",
  call: "call-1",
  path: "~/My Docs",
  change: false,
  why: "To read your notes",
  computer: "Ada's Mac",
  command: COMMAND,
  warning,
  state,
});

function card(content = request()) {
  return render(FolderRequestCard, { chat: "chat-1", content });
}

describe("a request for a folder", () => {
  it("shows the folder, the agent's words and the command", () => {
    const { text, lines } = card();
    expect(text()).toContain("Share ~/My Docs for the agent to read?");
    expect(lines()).toEqual([
      "The agent says: To read your notes",
      "On Ada's Mac, run:",
    ]);
    expect(text()).toContain(COMMAND);
    const change = card({ ...request(), change: true });
    expect(change.text()).toContain(
      "Share ~/My Docs for the agent to read and change?",
    );
  });

  it("copies the command on a tap", () => {
    const { target } = card();
    const copy = target.querySelector<HTMLButtonElement>(
      'button[aria-label="Copy the command"]',
    );
    copy?.click();
    expect(copied).toEqual([COMMAND]);
  });

  it("answers with its buttons", () => {
    const { click } = card();
    click("I've shared the folder");
    click("Not now");
    expect(sent).toEqual([
      { kind: "approve", chat: "chat-1", call: "call-1", allow: true },
      { kind: "approve", chat: "chat-1", call: "call-1", allow: false },
    ]);
  });

  it("warns of a folder that holds keys or logins", () => {
    const { lines } = card(request({ kind: "asked" }, KEYS));
    expect(lines()).toContain(KEYS);
  });

  it("waits for an answer on its way, then says how it ended", () => {
    const answering = card(request({ kind: "answering", allow: true }));
    expect(answering.lines()).toContain("Checking…");
    expect(answering.target.querySelectorAll(".buttons")).toHaveLength(0);
    const ended: [FolderRequestState, string][] = [
      [{ kind: "shared" }, "Shared ~/My Docs"],
      [{ kind: "not_shared" }, "Not shared yet"],
      [{ kind: "not_now" }, "Not now"],
    ];
    for (const [state, said] of ended) {
      expect(card(request(state)).lines()).toEqual([said]);
    }
  });
});
