import { flushSync } from "svelte";
import { afterEach } from "vitest";
import type { AccountView, SettingsRow } from "../../wasm/lexe_bot_wasm.js";
import { navigate } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import SettingsWindow from "../settings/SettingsWindow.svelte";
import { render } from "./mount.svelte";
import { settingsWithAccountRows } from "./settings";

afterEach(() => {
  views.settings = null;
});

/** Opens the supplied row from the Settings overview. */
export function openSetting(account: AccountView, row: SettingsRow) {
  views.settings = settingsWithAccountRows([row]);
  navigate("/settings", { replace: true });
  const page = render(SettingsWindow, {
    account,
    section: null,
    ondelete() {},
  });
  page.target.querySelector<HTMLElement>(".setting")!.click();
  flushSync();
  return page;
}

export const emailRow: SettingsRow = {
  item: { kind: "email" },
  label: "Email",
  value: null,
};
