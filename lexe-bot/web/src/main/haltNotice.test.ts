// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Client } from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import HaltNotice from "./HaltNotice.svelte";

const confirmDialog = vi.hoisted(() =>
  vi.fn(
    async (_: { title: string; body?: string; confirmLabel: string }) => true,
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
  confirmDialog.mockClear();
});

const halt = {
  title: "This home has stopped",
  body: "The log is shorter. It runs nothing until it is started over.",
  action: "Start over",
  confirm: "Start this home over? Do this only if you know why.",
};

describe("a halted home's notice", () => {
  it("says why, and starts the home over once confirmed", async () => {
    const { lines, click } = render(HaltNotice, { home: "h", halt });
    expect(lines()).toEqual([halt.body]);

    click("Start over");
    expect(confirmDialog).toHaveBeenCalledWith({
      title: halt.title,
      body: halt.confirm,
      confirmLabel: halt.action,
    });
    await vi.waitFor(() =>
      expect(sent).toEqual([{ kind: "start_over", home: "h" }]),
    );
  });

  it("sends nothing when the user cancels", async () => {
    confirmDialog.mockResolvedValueOnce(false);
    const { click } = render(HaltNotice, { home: "h", halt });
    click("Start over");
    await confirmDialog.mock.results[0].value;
    expect(sent).toEqual([]);
  });
});
