import { expect, it } from "vitest";
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { homeTitle } from "./sections";

it("has the home's id, which a rename keeps", () => {
  const [before, after] = ["Work laptop", "Desk"].map((name) =>
    homeTitle({ id: "laptop", name } as HomeView),
  );
  expect(before).toBe("home-laptop-title");
  expect(after).toBe(before);
});
