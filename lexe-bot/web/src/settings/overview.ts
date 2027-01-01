import type {
  SettingsAttention,
  SettingsAttentionTarget,
  SettingsCard,
  SettingsItem,
  SettingsOverview,
  SettingsRow,
} from "../../wasm/lexe_bot_wasm.js";
import { clientKind, zoneView } from "../lib/client";
import type { SendWith, Theme } from "../lib/device.svelte";
import { LOCAL_TZ, plural } from "../lib/format";
import { city } from "./about";

/** The appearance choices on this device. */
export const THEMES: [Theme, string][] = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

/**
 * The keys that can send a message on this device, by the names of its
 * keyboard. Either of Cmd+Enter and Ctrl+Enter sends on every keyboard.
 */
export function sendKeys(): [SendWith, string][] {
  const mod = /Mac/.test(navigator.platform) ? "Cmd" : "Ctrl";
  return [
    ["enter", "Enter"],
    ["mod-enter", `${mod}+Enter`],
  ];
}

// TODO(ai): Remove `RowItem`, `Row`, `Card` and `settingsCards` once the
// client lists the row, which it can when the app has the setting too.
/** What a row opens: a setting of the client's, or one of the web's alone. */
export type RowItem = SettingsItem | { kind: "send_with" };
export type Row = Omit<SettingsRow, "item"> & { item: RowItem };
export type Card = Omit<SettingsCard, "rows"> & { rows: Row[] };

const SEND_WITH: Row = {
  item: { kind: "send_with" },
  label: "Send with",
  value: null,
};

/** The client's cards, with the web's own row under Appearance. */
export function settingsCards(overview: SettingsOverview): Card[] {
  return overview.cards.map((card) => ({
    ...card,
    rows: card.rows.flatMap((row) =>
      row.item.kind === "appearance" ? [row, SEND_WITH] : [row],
    ),
  }));
}

/** The client's warnings, with a browser warning if notifications are blocked. */
export function settingsAttention(
  overview: SettingsOverview | undefined,
  blocked: boolean,
): SettingsAttention[] {
  if (!overview) return [];
  return blocked
    ? [...overview.attention, overview.blocked_notifications]
    : overview.attention;
}

/** Which device settings this browser and build can offer. */
export function settingsGates(permission: NotificationPermission | null) {
  return {
    notifications: permission !== null,
    mac: clientKind === "prod" || clientKind === "staging",
    // A touch screen's Enter always breaks the line.
    sendWith: !matchMedia("(pointer: coarse)").matches,
  };
}

/** Whether the overview and its details may show this row on this device. */
export function shownRow(
  { item }: Row,
  { notifications, mac, sendWith }: ReturnType<typeof settingsGates>,
): boolean {
  switch (item.kind) {
    case "notifications":
      return notifications;
    case "mac_download":
      return mac;
    case "send_with":
      return sendWith;
    case "share_feedback":
      return false;
    default:
      return true;
  }
}

/** The row's summary, taking the browser's settings into account. */
export function settingsValue(
  { item, value }: Row,
  theme: Theme,
  sendWith: SendWith,
  notify: boolean,
  permission: NotificationPermission | null,
): string | null {
  switch (item.kind) {
    case "time_zone": {
      const zone = item.zone ?? LOCAL_TZ;
      const place = zoneView(zone)?.name ?? city(zone);
      return item.zone ? place : `${place} · ${value ?? "This device"}`;
    }
    case "connector":
      return value ?? (item.tools === null ? null : plural(item.tools, "tool"));
    case "credits": {
      if (!item.balance) return value;
      const { left, tier } = item.balance;
      const balance = `${left.toLocaleString("en")} left`;
      return tier ? `${tier} · ${balance}` : balance;
    }
    case "shared_links":
      return plural(item.count, "link");
    case "appearance":
      return THEMES.find(([choice]) => choice === theme)?.[1] ?? null;
    case "send_with":
      return sendKeys().find(([choice]) => choice === sendWith)?.[1] ?? null;
    case "notifications":
      if (!notify) return "Off";
      if (permission === "denied") return "Blocked";
      return permission === "granted" ? "On" : "Off";
    case "keep_browser_unlocked":
      return item.on ? "On" : "Off";
    case "model":
    case "effort":
    case "approval":
    case "sending":
    case "memory":
    case "privacy":
    case "bots_and_routines":
    case "name":
    case "connection":
    case "connect_service":
    case "home":
    case "add_computer":
    case "recovery_code":
    case "email":
    case "password":
    case "account_number":
    case "lock":
    case "sign_out":
    case "delete_account":
    case "copies_of_files":
    case "mac_download":
    case "share_feedback":
    case "verification":
      return value;
  }
}

/** A stable row identifier, qualified by home and service where needed. */
export function rowId(item: RowItem) {
  switch (item.kind) {
    case "home":
      return `home/${item.home}`;
    case "connection":
      return `connection/${item.home}/${item.connection}`;
    case "connector":
      return `connector/${item.home}/${item.connector}`;
    default:
      return item.kind;
  }
}

/** The detail identifier a warning opens. */
export function attentionId(target: SettingsAttentionTarget) {
  switch (target.kind) {
    case "connection":
      return `connection/${target.home}/${target.connection}`;
    case "connector":
      return `connector/${target.home}/${target.connector}`;
    case "routine_key":
      return `routine_key/${target.routine}`;
    case "home_sandbox":
    case "home_update":
      return `${target.kind}/${target.home}`;
    case "recovery_code":
    case "email":
    case "notifications":
      return target.kind;
  }
}

/** The row to focus when its warning has gone away. */
export function attentionRow(id: string) {
  const [kind, home] = id.split("/");
  if (kind === "home_sandbox" || kind === "home_update") return `home/${home}`;
  if (kind === "routine_key") return "bots_and_routines";
  return id;
}
