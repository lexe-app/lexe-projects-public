// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });

describe("a press that pays, on the fake", () => {
  it("asks on a card that says it pays and what it settles", {
    timeout: 30_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("paying_press_waiting");
    const cable = () => views.chats.find((c) => c.title === "A USB-C cable");
    await until(() => expect(cable()).toBeDefined());
    dispatch({ kind: "open_chat", chat: cable()!.id });
    const asked = () =>
      views.blocks.items.find((block) => block.content.kind === "approval")
        ?.content;
    await until(() => expect(asked()).toBeDefined());

    expect(asked()).toMatchObject({
      name: "browser_click",
      why: "This commits your money. It can't be taken back.",
      preview: {
        subject: "other",
        name: "Press “Place your order” on shop.example",
        detail: null,
        rows: [
          {
            kind: "text",
            text:
              "Anker USB-C cable, $13.01 total ($11.99 + $1.02 tax), free " +
              "delivery Tue, Visa ending 4242",
          },
        ],
        notes: [],
      },
    });
  });
});
