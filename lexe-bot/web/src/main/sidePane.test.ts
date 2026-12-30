// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { HomeView, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { openPane, type PaneContent } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import SidePane from "./SidePane.svelte";

afterEach(() => {
  views.homes = [];
  views.session = null;
});

describe("the pane", () => {
  const dialog = () => document.querySelector("dialog.page-dialog");

  it("mounts the view its content's kind names", () => {
    views.session = { kind: "ready", account: { number: "1" } } as SessionView;
    views.homes = [{ id: "h", files: { file: null } } as unknown as HomeView];
    render(SidePane, {});

    // A page mounts the page's view.
    openPane({ kind: "page", home: "h", path: "~/a.html" }, "1");
    flushSync();
    expect(dialog()?.querySelector(".page-view")).not.toBeNull();

    // A kind the pane has no view for leaves the frame empty.
    const other = { kind: "other", home: "h", path: "~/a.html" };
    openPane(other as unknown as PaneContent, "1");
    flushSync();
    expect(dialog()).not.toBeNull();
    expect(dialog()?.querySelector(".page-view")).toBeNull();
  });
});
