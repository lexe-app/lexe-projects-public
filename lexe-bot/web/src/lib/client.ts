/**
 * `VITE_LEXE_BOT_CLIENT` selects the scripted fake, the recorded demo or
 * a deployment (`dev`, `staging` or `prod`). Builds must name a client.
 * Vite's dev server defaults to the fake and reads its scenario from
 * `?fake=<name>`. A dev stack also sets `VITE_LEXE_BOT_CLOUD_URL`.
 *
 * For `dev`, lexe.bot's backend is this page's origin: it serves the built
 * page, and Vite's dev server proxies `/v1` to it. For a deployment, it is
 * the client's own constant, which the app takes too.
 */

import type {
  Client,
  CountryView,
  ErrorView,
  FakeScenario,
  FakeWalletEnd,
  QrCode,
  ZoneView,
} from "../../wasm/lexe_bot_wasm.js";
import { demoBuild, demoStartIndex } from "./demo";

/** The fake and demo each run an in-memory account. */
export type ClientKind = "fake" | "demo" | "dev" | "staging" | "prod";

const env = import.meta.env;

const named = env.VITE_LEXE_BOT_CLIENT;
export const clientKind: ClientKind =
  named === "demo" || named === "dev" || named === "staging" || named === "prod"
    ? named
    : "fake";

/** What the page shows a person it runs, or null for prod's client. */
export const CLIENT_LABELS: Record<ClientKind, string | null> = {
  demo: "Demo: a recorded chat",
  fake: "Demo: a pretend account",
  dev: "Dev: a stack on this machine",
  staging: "Staging",
  prod: null,
};

/** What each of the fake's scenarios (`lexe_bot_client::fake`) starts as. */
export const FAKE_SCENARIOS: Record<FakeScenario, string> = {
  signed_out: "Signed out",
  signed_in: "Signed in, with a few chats",
  demo: "Signed in, with Cloud playing recorded chats",
  first_chat: "Signed in, to an account with no chat yet",
  first_chat_free: "Signed in, to a free account with no chat yet",
  invite_required: "Signed out, where signing up needs an invite",
  sign_up_unfinished: "Signed out, with a sign-up begun on this device",
  code_sign_up: "Awaiting the code that a sign-up mailed",
  code_sign_in: "Awaiting the code that a sign-in mailed",
  code_wrong: "Awaiting a sign-in's code, with a wrong one entered",
  code_spent: "Awaiting a sign-in's code, which has expired",
  email_taken: "Awaiting a sign-up's code, for an address taken since",
  sync_offline: "Signed in, with the server out of reach",
  sync_refused: "Signed in, with the server refusing this device's copy",
  sync_connecting:
    "Signed in, with the server reached a few seconds later, and the " +
    "settings not read until then",
  sync_slow:
    "Signed in, where the server takes a few seconds to take each change",
  cloud_start_failed: "Signed in, with the cloud home failing to start",
  cloud_no_host: "Signed in, with no host free for the cloud home",
  delete_fails: "Signed in, where deleting a machine home fails",
  delete_payment_pending:
    "Signed in, where deleting the account is refused for a payment",
  deleted_elsewhere: "Signed in, until the account is deleted elsewhere",
  reset_elsewhere: "Signed in, until the account is reset elsewhere",
  email_none: "Signed in, with no email",
  email_adding: "Signed in, adding an email, its code awaited",
  email_changing: "Signed in, changing the email, its code awaited",
  email_refused: "Signed in, where each change to the email is refused",
  email_undeliverable: "Signed in, where the mail provider refuses the email",
  no_credit: "Signed in, out of credit, below zero, taking cards alone",
  credits_fail: "Signed in, where each credit page fails once",
  deposit_kept:
    "Signed in, with the cloud home's key kept for unattended wakes",
  deposit_earlier: "Signed in, with the key kept and an earlier copy",
  deposit_failed: "Signed in, where keeping the cloud home's key fails",
  sandbox_in_force: "Signed in, with Work laptop's sandbox in force",
  sandbox_off: "Signed in, with Work laptop's sandbox off",
  sandbox_off_waiting:
    "Signed in, with a command on Work laptop asking first, its sandbox off",
  update_ready: "Signed in, with Work laptop's update ready",
  update_refused: "Signed in, where Work laptop refuses its update",
  plan_none: "Signed in, with no plan",
  plan_week_spent: "Signed in, with the week's credits used up and no debt",
  plan_no_extra: "Signed in, with weekly credits left and no extra credits",
  plan_used_up: "Signed in, owing 1,234 credits past the week's allowance",
  plan_lapsed: "Signed in, with the plan ended 40 days ago, renewal off",
  plan_cancelled: "Signed in, with the plan cancelled",
  plan_comped: "Signed in, with the plan given by Lexe",
  resume_refused: "Signed in, where resuming the plan's renewal is refused",
  checkout_paid: "Signed in, with no plan, where each payment is paid",
  checkout_fails: "Signed in, with no plan, where each payment fails",
  checkout_expires: "Signed in, with no plan, where each payment's page closes",
  routine_waits: "Signed in, with a routine's run waiting for your approval",
  routine_missed: "Signed in, with routines that missed their one time",
  routine_replied: "Signed in, with a routine's reply you haven't seen",
  bots: "Signed in, with two bots, a routine in no bot and a reminder",
  computer_deleted: "Signed in, with the plan broken and no cloud computer",
  computer_deleted_apple:
    "Signed in, with a plan bought through Apple that broke and no cloud computer",
  computer_deleted_active: "Signed in, with no cloud computer, made when used",
  computer_new: "Signed in, with the cloud home on a new computer",
  wallet_connected: "Signed in, with a wallet that renews the plan",
  wallet_retrying: "Signed in, with the plan due, its wallet's try failed",
  wallet_revoked: "Signed in, with the wallet's connection revoked",
  wallet_expired: "Signed in, with the wallet's connection expired",
  connect_rejected: "Signed in, where each wallet refuses its connection",
  connect_expires: "Signed in, where nobody approves a wallet's connection",
  wallet_waits:
    "Signed in, with no plan, where a wallet's connection and payments wait " +
    "until you end them",
  wallet_charge_slow:
    "Signed in, with no plan, where the wallet pays a while after each charge",
  wallet_charge_fails:
    "Signed in, with no plan, where the wallet refuses each charge",
  invoice_paid: "Signed in, where each invoice is paid",
  invoice_expires: "Signed in, where each invoice expires unpaid",
  connections_none: "Signed in, with nothing connected to the cloud home",
  mail_connected: "Signed in, with your mail at Google connected",
  two_mail_accounts: "Signed in, with personal and work mail at Google",
  send_auto:
    "Signed in, with mail sent without asking, and an offer to connect mail",
  files_connected:
    "Signed in, with files at Dropbox and Google connected, and a chat " +
    "that moved one between them",
  photos: "Signed in, with a chat of a turned photo and three pictures",
  connection_broken: "Signed in, with your Microsoft connection broken",
  connection_flow_open: "Signed in, with a flow open that connects your mail",
  connections_unavailable: "Signed in, where the cloud home connects nothing",
  offer_waiting: "Signed in, with a chat waiting at an offer to connect mail",
  offer_adding:
    "Signed in, with a chat waiting at an offer to add mail to a calendar's " +
    "account",
  connectors_connected:
    "Signed in, with HEY, Fastmail, and a server by address connected. " +
    "TickTick needs a new token",
  connector_offer_waiting:
    "Signed in, with a chat waiting at an offer to connect HEY",
  two_connector_accounts: "Signed in, with two accounts at HEY",
  connector_another_waiting: "In a chat offering a second account at HEY",
  connector_call_waiting:
    "Signed in, with a chat waiting at a HEY tool's call that sends mail",
  event_change_waiting:
    "Signed in, with a chat waiting at a change of an event in your calendar",
  event_add_waiting:
    "Signed in, with a chat waiting at a new event for your calendar",
  event_change_silent_waiting:
    "Signed in, with a chat waiting at a change of an event that emails no " +
    "guest",
  event_delete_waiting:
    "Signed in, with a chat waiting at a delete of a repeating event",
  connection_fails: "Signed in, where each flow that connects mail fails",
  connection_expires: "Signed in, where each flow that connects mail expires",
  home_halted: "Signed in, with the cloud home halted",
  home_unreachable: "Signed in, with the cloud home unreachable",
  disk_third_used: "Signed in, with the cloud home's disk a third used",
  disk_almost_full: "Signed in, with the cloud home's disk almost full",
  files_asleep:
    "Signed in, with the cloud home asleep, and copies here of a few files " +
    "opened there",
  files_change: "Signed in, where each file opened changes a little later",
  files_fall_asleep:
    "Signed in, where the cloud home falls asleep after a file is opened",
  model_quiet: "Signed in, where the model says nothing for 25 s each turn",
  effort_fixed:
    "Signed in, with the effort for new chats set to High in Settings",
  effort_refused:
    "Signed in, where the cloud home refuses each change of a chat's effort",
  memory_undated:
    "Signed in, with Cloud's memory an older text, whose lines have no dates",
  memory_empty: "Signed in, with nothing in Cloud's memory yet",
  memory_full: "Signed in, with no room left in Cloud's memory",
  memory_off: "Signed in, with memory turned off, and its notes kept",
  secrets_kept:
    "Signed in, with the cloud home asleep, keeping three secrets, one of " +
    "which a chat typed into a page",
  secrets_full: "Signed in, with the cloud home asleep, keeping all it may",
  browser_hand_over:
    "Signed in, with a chat waiting at the agent's hand-over of its browser",
  browser_elsewhere:
    "Signed in, at a hand-over, with another device holding the browser",
  paying_press_waiting:
    "Signed in, with a chat waiting at a press that pays in the browser",
  cut_thinking: "Signed in, with a chat whose turn was cut off in a thought",
  cut_answer: "Signed in, with a chat whose turn was cut off in its reply",
  cut_after_calls:
    "Signed in, with a chat whose turn was cut off in a thought after a call",
  continued_thinking:
    "Signed in, with a chat that went on from a turn cut off in a thought",
  continued_answer:
    "Signed in, with a chat that went on from a turn cut off in its reply",
  continued_after_calls:
    "Signed in, with a chat that went on from a turn cut off after a call",
  continued_cut_again:
    "Signed in, with a chat whose turn was cut off again as it went on",
  desktop_shown: "Signed in, with Cloud's desktop showing a recorded screen",
  files_linked:
    "Signed in, with a chat whose reply links three files and a folder",
  methods_no_plan: "Signed in, with no plan, an Alby Hub and a Visa",
  methods:
    "Signed in, with the plan renewed by an Alby Hub, credits bought by a " +
    "Coinos, and a Visa",
  plan_extra_in_use:
    "Signed in, with this week's credits used up, spending saved credits",
  plan_renewal_off: "Signed in, with renewal off and the Coinos expired",
  plan_due: "Signed in, with the plan due, the Alby Hub's try failed",
  plan_due_card: "Signed in, with the plan due, the Visa declined",
  plan_paused: "Signed in, with the plan due and paused past its grace",
  plan_retry_fails: "Signed in, with the plan due, where each retry fails",
  plan_ended: "Signed in, with the plan ended as renewal was off",
  plan_apple: "Signed in, with the plan bought through Apple, which renews it",
  plan_apple_ended: "Signed in, with a plan bought through Apple that ended",
  plan_apple_ends:
    "Signed in, with the plan bought through Apple, its renewal off there",
  plan_apple_then_card:
    "Signed in, with the plan paid through Apple, then the Visa renews it",
  plan_apple_retrying:
    "Signed in, with the plan paused while Apple retries its charge",
  free_day_left: "Signed in on Free, with 62 of the day's 100 credits left",
  free_day_low: "Signed in on Free, with 8 of the day's 100 credits left",
  free_day_spent: "Signed in on Free, with the day's credits used up",
  free_door: "Signed in on Free, with no email, so the day's credits wait",
  free_trial: "Signed in on Free, with 2,400 of a trial's credits left",
  free_computer_spent:
    "Signed in on Free, a trial spent, so Cloud runs without its computer",
  model_choice_slow: "Cloud confirms a model choice after a delay",
  model_choice_refused: "Cloud refuses a model choice after a delay",
  privacy_lock: "Both homes enforce TEE models only",
  privacy_race: "Another device restores the privacy lock during an edit",
  privacy_stacked: "The privacy lock and confirmations wait to upload",
  shared_links: "Shared files, a pending approval and an offline computer",
  chat_snapshots: "Share a snapshot of a chat",
  chat_snapshot_fails: "Snapshot publication fails",
  privacy_model_choice:
    "Switch an existing TEE chat to a model outside a TEE on a laptop",
  incognito: "Signed in, with computers that offer incognito chats",
};

/** `?fake=<name>` named a scenario the fake doesn't have. */
export class UnknownScenario extends Error {
  constructor(readonly scenario: string) {
    super(`The fake has no scenario ${scenario}`);
  }
}

/**
 * The verdict that signing up would give on a new password: an error, or
 * null if it passes. Quick enough for each keystroke; set once the client
 * has loaded.
 */
export let checkPassword: (
  password: string,
  email: string | null,
) => ErrorView | null = () => null;

/** An amount of USD micro-dollars in words, as the core says every amount. */
export let creditWords: (micro: number) => string = () => "";

/** An amount of USD cents in words: `$25`. */
export let dollarWords: (cents: number) => string = () => "";

/** The credit a top-up of `cents` buys, in words: `25,000 credits`. */
export let topUpCreditWords: (cents: number) => string = () => "";

/** `data`'s QR code, without its quiet zone; null past what one holds. */
export let qrCode: (data: string) => QrCode | null = () => null;

/** Every country, by name, with its time zones, as the core lists them. */
export let countries: CountryView[] = [];

/** Where an IANA time zone is; null for one of no country, such as `UTC`. */
export let zoneView: (zone: string) => ZoneView | null = () => null;

/** How long a home's Trash keeps what is in it, in a sentence. */
export let trashNote: () => string = () => "";

/**
 * Ends what waits on a wallet, as it or its user would: in the fake's
 * scenario `wallet_waits` alone, else null.
 */
export let endWallet: ((end: FakeWalletEnd) => void) | null = null;

export async function makeClient(): Promise<Client> {
  const startIndex =
    demoBuild && location.pathname === "/"
      ? demoStartIndex(location.search)
      : undefined;
  const wasm = await import("../../wasm/lexe_bot_wasm.js");
  await wasm.default();
  checkPassword = wasm.checkPassword;
  creditWords = wasm.creditWords;
  dollarWords = wasm.dollarWords;
  topUpCreditWords = wasm.topUpCreditWords;
  qrCode = wasm.qrCode;
  countries = wasm.countries();
  zoneView = wasm.zoneView;
  trashNote = wasm.trashNote;
  console.info(`lexe.bot runs the ${clientKind} client`);
  const device = deviceName(navigator.userAgent);
  const demo = async () => {
    const base = `${location.origin}/tapes`;
    const manifest = import.meta.env.LEXE_BOT_DEMO_MANIFEST;
    let stories = import.meta.env.LEXE_BOT_DEMO_STORIES;
    if (manifest) {
      const list = await fetch(manifest);
      if (!list.ok) throw new Error("Could not load demo stories.json");
      stories = await list.text();
    }
    return startIndex === undefined
      ? wasm.Client.demo(base, stories)
      : wasm.Client.demo(base, stories, startIndex);
  };
  switch (clientKind) {
    case "demo":
      return demo();
    case "dev":
      return wasm.Client.dev(
        location.origin,
        required("VITE_LEXE_BOT_CLOUD_URL"),
        device,
      );
    case "staging":
      return wasm.Client.staging(device);
    case "prod":
      return wasm.Client.prod(device);
    case "fake": {
      const scenario = fakeScenario();
      if (scenario === "demo") return demo();
      const client = wasm.Client.fake(scenario);
      if (scenario === "wallet_waits") {
        endWallet = (end) => client.endWallet(end);
      }
      return client;
    }
  }
}

/**
 * The scenario the fake starts in: under Vite's dev server, the one that
 * `?fake=<name>` names, or `signed_in` for `?signed-in`; else signed out.
 */
function fakeScenario(): FakeScenario {
  if (!env.DEV) return "signed_out";
  const params = new URLSearchParams(location.search);
  const name =
    params.get("fake") ??
    (params.has("signed-in") ? "signed_in" : "signed_out");
  if (!Object.hasOwn(FAKE_SCENARIOS, name)) throw new UnknownScenario(name);
  return name as FakeScenario;
}

function required(name: keyof ImportMetaEnv): string {
  const value = env[name];
  if (typeof value !== "string" || !value) {
    throw new Error(`${name} is unset, which a dev client needs`);
  }
  return value;
}

/** What tells this device apart from the user's others: `Firefox on Linux`. */
export function deviceName(userAgent: string): string {
  const browsers: [RegExp, string][] = [
    [/Edg\//, "Edge"],
    [/Firefox\//, "Firefox"],
    [/Chrome\//, "Chrome"],
    [/Safari\//, "Safari"],
  ];
  const systems: [RegExp, string][] = [
    [/iPhone/, "iPhone"],
    [/iPad/, "iPad"],
    [/Android/, "Android"],
    [/Mac OS X|Macintosh/, "macOS"],
    [/Windows/, "Windows"],
    [/CrOS/, "ChromeOS"],
    [/Linux/, "Linux"],
  ];
  const browser = browsers.find(([re]) => re.test(userAgent))?.[1];
  const system = systems.find(([re]) => re.test(userAgent))?.[1];
  if (browser && system) return `${browser} on ${system}`;
  return browser ?? system ?? "A browser";
}
