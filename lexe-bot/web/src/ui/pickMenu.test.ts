// @vitest-environment happy-dom
import { createRawSnippet, flushSync } from "svelte";
import { compile } from "svelte/compiler";
import { describe, expect, it } from "vitest";
import { render } from "../test/mount.svelte";
import PickGroup from "./PickGroup.svelte";
import PickMenu from "./PickMenu.svelte";

// Node's, which the app's types leave out. Tests run in `web/`.
const fs = "node:fs";
const { readFileSync } = await import(/* @vite-ignore */ fs);

/** The picker with `props`, opened, and its own stylesheet. */
function opened(props: {
  look?: "pill" | "field" | "button";
  id?: string;
  describedBy?: string;
}) {
  const path = "src/ui/PickMenu.svelte";
  const { css } = compile(readFileSync(path, "utf8"), { filename: path });
  const page = render(PickMenu, {
    label: "Model",
    picked: "GLM 5.3",
    ...props,
    children: createRawSnippet(() => ({ render: () => "<p>Rows</p>" })),
  });
  // In the page's body, which goes after the test.
  const style = page.target.appendChild(document.createElement("style"));
  style.textContent = `:root { --surface-2: #eee; }\n${css!.code}`;
  page.click("GLM 5.3");
  return {
    button: page.target.querySelector("button")!,
    menu: page.target.querySelector("[role=menu]")!,
  };
}

describe("PickMenu", () => {
  it("draws its button as a quiet pill, a field or a standard button", () => {
    const drawn = (look?: "pill" | "field" | "button") => {
      const { button } = opened({ look });
      const { height, minHeight } = getComputedStyle(button);
      const kit = ["ghost", "secondary", "sm"].filter((name) =>
        button.classList.contains(name),
      );
      return [...kit, height, minHeight];
    };
    expect(drawn()).toEqual(["ghost", "32px", ""]);
    expect(drawn("pill")).toEqual(["ghost", "32px", ""]);
    expect(drawn("field")).toEqual(["ghost", "auto", "44px"]);
    // Its size is the kit's own, whose stylesheet isn't here.
    expect(drawn("button")).toEqual(["secondary", "sm", "", ""]);
  });

  it("fills a standard button while its menu is open", () => {
    const { button } = opened({ look: "button" });
    const fill = () => getComputedStyle(button).backgroundColor;
    expect(fill()).toBe("#eee");
    button.click();
    flushSync();
    expect(fill()).toBe("");
  });

  it("scrolls a long list, whatever its look", () => {
    for (const look of ["pill", "field", "button"] as const) {
      const style = getComputedStyle(opened({ look }).menu);
      expect(style.overflowY).toBe("auto");
      expect(style.maxHeight).toBe("min(50dvh, 384px)");
      // The page behind stays where it is at either end of the list.
      expect(style.getPropertyValue("overscroll-behavior")).toBe("contain");
    }
  });

  it("names its button by label and pick, with its id and description", () => {
    const { button } = opened({ id: "model", describedBy: "hint" });
    expect(button.id).toBe("model");
    expect(button.getAttribute("aria-label")).toBe("Model: GLM 5.3");
    expect(button.getAttribute("aria-describedby")).toBe("hint");
  });
});

describe("PickGroup", () => {
  it("titles its choices as one group", () => {
    const { target } = render(PickGroup, {
      title: "TEE",
      children: createRawSnippet(() => ({ render: () => "<p>GLM 5.3</p>" })),
    });
    const group = target.querySelector("fieldset")!;
    expect(group.querySelector("legend")?.textContent).toBe("TEE");
    expect(group.querySelector("p")?.textContent).toBe("GLM 5.3");
  });
});
