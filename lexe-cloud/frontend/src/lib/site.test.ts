import { expect, test } from "vitest";
import { bannerText } from "./site.svelte";

test("names the environment outside prod", () => {
  expect(bannerText("staging", "/app")).toBe(
    "Staging. Money here is fake, and accounts and desktops may be deleted without notice.",
  );
  expect(bannerText("dev", "/admin")).toBe(
    "Dev. The fleet and the money are fake.",
  );
  expect(bannerText("prod", "/app")).toBeNull();
});

test("shows no banner on the landing page or without the site", () => {
  expect(bannerText("staging", "/")).toBeNull();
  expect(bannerText(null, "/app")).toBeNull();
});
