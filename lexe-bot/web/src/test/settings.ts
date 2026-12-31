import {
  type AccountView,
  type BotsView,
  Client,
  type FakeScenario,
  type HomeView,
  type SettingsCardKind,
  type SettingsItem,
  type SettingsOverview,
  type SettingsRow,
  type SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { verificationView } from "./verification";

/** Reads the matching view from a second fake account without changing the app. */
function snapshot(scenario: FakeScenario, item: SettingsItem["kind"]) {
  const client = Client.fakeForTests(scenario);
  let homes: HomeView[] = [];
  let account: AccountView | undefined;
  let bots: BotsView | undefined;
  let settings: SettingsView | null = null;
  let subscription: ReturnType<Client["subscribe"]> | undefined;
  const signal = AbortSignal.timeout(10_000);
  return new Promise<{
    account: AccountView;
    homes: HomeView[];
    bots: BotsView | undefined;
    settings: SettingsView;
    overview: SettingsOverview;
  }>((resolve, reject) => {
    signal.addEventListener(
      "abort",
      () => reject(new Error(`Waiting for ${scenario} Settings`)),
      { once: true },
    );
    subscription = client.subscribe((update) => {
      if (update.kind === "homes") homes = update.homes;
      if (update.kind === "session" && update.session.kind === "ready")
        account = update.session.account;
      if (update.kind === "bots" && update.bots) bots = update.bots;
      if (update.kind === "settings") settings = update.settings;
      const overview = settings?.overview;
      if (
        !settings ||
        settings.loading ||
        !account ||
        !homes.length ||
        !overview
      )
        return;
      if (
        !overview.cards.some(({ rows }) =>
          rows.some((row) => row.item.kind === item),
        )
      )
        return;
      if (scenario === "bots" && !bots) return;
      resolve({ account, homes, bots, settings, overview });
    });
  }).finally(() => {
    subscription?.close();
    subscription?.free();
    client.free();
  });
}

function card(overview: SettingsOverview, kind: SettingsCardKind) {
  const card = overview.cards.find((card) => card.kind === kind);
  if (!card) throw new Error(`Missing ${kind} card`);
  return card;
}

/** Combines the same fake accounts as the client's pictured Settings test. */
export async function picturedSettings() {
  const [base, privacy, files, services, shares] = await Promise.all([
    snapshot("bots", "effort"),
    snapshot("privacy_lock", "privacy"),
    snapshot("files_connected", "connection"),
    snapshot("connectors_connected", "connector"),
    snapshot("shared_links", "shared_links"),
  ]);
  const cloud = (homes: HomeView[]) =>
    homes.find((home) => home.kind === "cloud")!;
  const google = cloud(files.homes).connections.find(
    (item) => item.provider === "google",
  )!;
  const ticktick = cloud(services.homes).connectors.find(
    (item) => item.name === "TickTick",
  )!;
  const email = "alex@example.com";
  const account = {
    ...base.account,
    email,
    no_recovery_code: true,
    shares: shares.account.shares,
  };
  const id = cloud(base.homes).id;
  const homes = base.homes.map(
    (home): HomeView =>
      home.id === id
        ? {
            ...home,
            enforces_tee_only: true,
            connect: cloud(services.homes).connect,
            connections: [
              {
                ...google,
                address: email,
                grants: ["mail", "calendar", "files"],
              },
            ],
            connectors: [
              { ...ticktick, state: { kind: "connected" } as const },
            ],
          }
        : { ...home, enforces_tee_only: true },
  );

  const agent = card(base.overview, "agent");
  const privacyRow = card(privacy.overview, "agent").rows.find(
    (row) => row.item.kind === "privacy",
  )!;
  agent.rows.splice(
    agent.rows.findIndex((row) => row.item.kind === "bots_and_routines"),
    0,
    privacyRow,
  );
  card(base.overview, "you").rows[0].value = "Alex";
  const linksRow = card(shares.overview, "account").rows.find(
    (row) => row.item.kind === "shared_links",
  )!;
  const accountRows = card(base.overview, "account").rows;
  accountRows.find((row) => row.item.kind === "email")!.value = email;
  accountRows.splice(
    accountRows.findIndex((row) => row.item.kind === "lock"),
    0,
    linksRow,
  );
  card(base.overview, "connections").rows = [
    {
      item: { kind: "connection", home: id, connection: google.id },
      label: email,
      value: "Mail, calendar, Drive",
    },
    {
      item: {
        kind: "connector",
        home: id,
        connector: ticktick.id,
        tools: ticktick.tools.length,
      },
      label: ticktick.name,
      value: "Tasks",
    },
    {
      item: { kind: "connect_service", homes: [id] },
      label: "Connect a service",
      value: null,
    },
  ];
  base.overview.attention = [
    { target: { kind: "recovery_code" }, label: "Make a new recovery code" },
  ];
  const settings = {
    ...base.settings,
    privacy: privacy.settings.privacy,
    about: { ...base.settings.about, name: "Alex" },
    overview: base.overview,
  };
  return { account, homes, settings, bots: base.bots };
}

/** A test settings view with the supplied rows in its Account card. */
export function settingsWithAccountRows(rows: SettingsRow[]): SettingsView {
  return {
    about: {
      name: null,
      max_name_chars: 60,
      tz: null,
      name_changed: null,
      tz_changed: null,
    },
    deposit: { kind: "not_kept", reason: { kind: "never_opened" } },
    earlier_deposits: [],
    memory: true,
    mode: "ask",
    model: null,
    model_fixed: false,
    new_chat_model: null,
    send: {
      mode: "ask",
      label: "",
      detail: "",
      mail: "",
      confirm: { title: "", body: "", action: "" },
    },
    verification: verificationView(),
    version: "",
    overview: {
      cards: [{ kind: "account", title: "Account", rows }],
      attention: [],
      blocked_notifications: {
        label: "Notifications blocked",
        target: { kind: "notifications" },
      },
    },
  };
}
