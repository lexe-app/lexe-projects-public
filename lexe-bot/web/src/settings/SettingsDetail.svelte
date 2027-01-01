<script lang="ts">
import { tick, untrack } from "svelte";
import type {
  AccountView,
  DeletionState,
  FileCache,
  SettingsRow,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import EffortPicker from "../chat/EffortPicker.svelte";
import ModelPicker from "../chat/ModelPicker.svelte";
import { providerName } from "../connections/connections";
import HomeConnections from "../connections/HomeConnections.svelte";
import { announce } from "../lib/announce.svelte";
import { device } from "../lib/device.svelte";
import { router } from "../lib/router.svelte";
import { dispatch, setSettings, views } from "../lib/views.svelte";
import { removing } from "../main/homes";
import {
  type AccountChange,
  accountControls,
  type Request,
  unlockedChoice,
} from "../privacy/controls";
import PrivacyPicker from "../privacy/PrivacyPicker.svelte";
import PrivacySettings from "../privacy/PrivacySettings.svelte";
import Routines from "../routines/Routines.svelte";
import KeepUnlocked from "../session/KeepUnlocked.svelte";
import { confirmDialog } from "../ui/confirm";
import MacApp from "../ui/MacApp.svelte";
import AboutYou from "./AboutYou.svelte";
import AccountEmail from "./AccountEmail.svelte";
import AccountPassword from "./AccountPassword.svelte";
import AccountRecovery from "./AccountRecovery.svelte";
import CloudKey from "./CloudKey.svelte";
import ConnectService from "./ConnectService.svelte";
import HomeDetails from "./HomeDetails.svelte";
import HomeMemory from "./HomeMemory.svelte";
import NotifySetting from "./NotifySetting.svelte";
import OptionList from "./OptionList.svelte";
import { sendKeys, THEMES } from "./overview";
import {
  detailPath,
  enterDetail,
  fragmentId,
  returnFromDetail,
  settingsBack,
} from "./places";
import SettingsBack from "./SettingsBack.svelte";
import SharedLinks from "./SharedLinks.svelte";
import { stillAsking } from "./sandbox";
import Verification from "./Verification.svelte";
import { INTRO as VERIFICATION_INTRO } from "./verification";

/** A Settings detail with a title, a return link, and the settings it edits. */
let {
  account,
  settings,
  row,
  detail,
  action,
}: {
  account: AccountView;
  settings: SettingsView;
  /** The matching overview row, if this detail has one. */
  row: SettingsRow | undefined;
  /** The URL's detail ID, which can include a home and service ID. */
  detail: string;
  /** An editor to open or a control ID to focus on arrival. */
  action: string | null;
} = $props();

const APPROVALS: ["ask" | "auto", string][] = [
  ["ask", "Ask me first"],
  ["auto", "Go ahead without asking"],
];
const FILE_CACHES: [FileCache, string][] = [
  ["off", "None"],
  ["mb100", "Up to 100 MB"],
  ["mb500", "Up to 500 MB"],
  ["gb1", "Up to 1 GB"],
];

const item = $derived(row?.item);
const [kind, id, connectionId] = $derived(detail.split("/"));
const home = $derived(views.homes.find((entry) => entry.id === id));
const connection = $derived(
  kind === "connection" && home?.connections.find((entry) => entry.id === connectionId),
);
const connector = $derived(
  kind === "connector" && home?.connectors.find((entry) => entry.id === connectionId),
);
const routine = $derived(
  kind === "routine_key" && views.routines.find((entry) => entry.id === id),
);
const privacy = $derived(accountControls(views));
const openHome = $derived(
  kind === "home" || kind === "home_sandbox" || kind === "home_update",
);
const title = $derived.by(() => {
  if (connection) return providerName(connection.provider);
  if (connector) return connector.name;
  if (openHome && home) return home.name;
  if (kind === "routine_key") return "Cloud's key";
  return row?.label ?? "Setting unavailable";
});
const back = $derived(settingsBack() ?? "/settings");
let removal = $state.raw<{ name: string; state: DeletionState | null } | null>(
  null,
);
const headingId = $derived.by(() => {
  switch (kind) {
    case "name":
      return "about-title";
    case "shared_links":
      return "shared-links-title";
    case "verification":
      return "verification-title";
  }
});
let heading = $state<HTMLHeadingElement>();

$effect(() => {
  if (!removal) return;
  if (home) {
    const state = home.deletion?.state;
    // On retry the previous error can still be in the view.
    if (state?.kind === "failed" && state !== removal.state) removal = null;
    return;
  }
  // The list and the detail get separate updates from the client.
  const listed = settings.overview?.cards.some(({ rows }) =>
    rows.some(({ item }) => item.kind === "home" && item.home === id),
  );
  if (listed) return;

  const { name } = removal;
  removal = null;
  untrack(() => {
    const fromDetail = new URL(back, location.origin).searchParams.has(
      "detail",
    );
    returnFromDetail(fromDetail ? "/settings" : back);
    announce(`${name} removed.`);
  });
});

// A saved link can name the control within a detail page.
$effect(() => {
  const title = heading;
  if (!title) return;
  const target = router.hash
    ? fragmentId(router.hash)
    : untrack(() => {
        if (kind === "home_sandbox") return `sandbox-${id}`;
        if (kind === "home_update") return `update-${id}`;
        return action === "edit" ? "" : action;
      });
  void tick().then(() => {
    if (!title.isConnected || document.querySelector("dialog[open]")) return;
    (target && document.getElementById(target) || title).focus();
  });
});

async function sendUnasked({ send }: SettingsView) {
  const { title, body, action } = send.confirm;
  if (!(await confirmDialog({ title, body, confirmLabel: action }))) return;
  if (views.settings) setSettings(views.settings, { send: "auto" });
}

function pickSend(send: "ask" | "auto") {
  if (send === "ask") return setSettings(settings, { send });
  void sendUnasked(settings);
  return false;
}

const changePrivacy: Request<AccountChange> = (snapshot, change) => {
  if (snapshot !== privacy || settings !== views.settings) return;
  if (change.kind === "locked_model") {
    return setSettings(settings, {
      model: change.model ?? settings.model,
      model_fixed: change.model !== null,
    });
  }
  dispatch({ kind: "set_privacy", seen: snapshot.preferences.seen, change });
};

function modelName(id: string | null) {
  return views.models.find((model) => model.id === id)?.name ?? id;
}

function pickDefault(
  mode: "locked" | "unlocked",
  snapshot: NonNullable<typeof privacy>,
  model: string | null,
) {
  changePrivacy(
    snapshot,
    mode === "locked"
      ? { kind: "locked_model", model }
      : {
          kind: "unlocked_model",
          value: unlockedChoice(snapshot.preferences.asked.unlocked_model, model),
        },
  );
}
</script>

<div class="detail">
  <div class="sheet">
    <header>
      <SettingsBack href={back} />
      <h1 id={headingId} tabindex="-1" bind:this={heading}>{title}</h1>
    </header>

    <div class="card">
      {#if openHome && home}
        <HomeDetails
          {home}
          onremoval={(home) => {
            removal = home
              ? { name: home.name, state: home.deletion?.state ?? null }
              : null;
          }}
          updateHelp={kind === "home_update"}
        />
      {:else if home && (connection || connector)}
        <p class="hint">On {home.name}</p>
        <HomeConnections
          {home}
          place={{ kind: connection ? "connection" : "connector", id: connectionId }}
        />
      {:else if kind === "routine_key"}
        <CloudKey />
        {#if routine}<Routines routines={[routine]} adds={false} />{/if}
      {:else if item?.kind === "connect_service"}
        <ConnectService homes={item.homes} />
      {:else if item?.kind === "name" || item?.kind === "time_zone"}
        <p class="hint">
          Your agent uses this name and time zone in every chat. You can also
          tell your agent to change the name or time zone.
        </p>
        <AboutYou about={settings.about} field={item.kind} />
      {:else if item?.kind === "model"}
        {@const model = modelName(item.model)}
        {#if privacy}
          {@const mode = privacy.preferences.in_force.tee_only ? "locked" : "unlocked"}
          <PrivacyPicker
            view={privacy}
            {mode}
            label={row?.label ?? "Model for new chats"}
            lastModel={model ?? null}
            prices
            onlast={(snapshot) => pickDefault(mode, snapshot, null)}
            onpick={(snapshot, picked) => pickDefault(mode, snapshot, picked.id)}
          />
        {:else}
          <ModelPicker
            field
            models={views.models}
            credits={views.credits}
            value={item.model}
            label={row?.label ?? "Model for new chats"}
            lastModel={model ?? null}
            lastUsed={{
              chosen: !settings.model_fixed,
              onpick: () => setSettings(settings, { model_fixed: false }),
            }}
            onpick={(model) => setSettings(settings, { model, model_fixed: true })}
          />
        {/if}
      {:else if item?.kind === "effort"}
        <EffortPicker
          field
          efforts={item.levels}
          value={settings.effort ?? null}
          label={row?.label ?? "Effort for new chats"}
          waits={settings.loading ? "unnamed" : settings.pending ? "named" : null}
          lastUsed={{
            chosen: !settings.effort_fixed,
            onpick: () => dispatch({ kind: "unfix_new_chat_effort" }),
          }}
          onpick={(effort) => dispatch({ kind: "fix_new_chat_effort", effort })}
        />
      {:else if item?.kind === "approval"}
        <fieldset class="choice">
          <legend>Before the agent changes things</legend>
          <OptionList
            name="mode"
            options={APPROVALS}
            value={settings.mode}
            onpick={(mode) => setSettings(settings, { mode })}
          />
          {#if settings.mode === "auto"}
            {#each stillAsking(views.homes) as line (line)}
              <p class="hint">{line}</p>
            {/each}
          {/if}
        </fieldset>
      {:else if item?.kind === "sending"}
        <fieldset class="choice" aria-describedby="send-hint">
          <legend>{settings.send.label}</legend>
          <OptionList
            name="send"
            options={APPROVALS}
            value={settings.send.mode}
            onpick={pickSend}
          />
          <p class="hint" id="send-hint">{settings.send.detail}</p>
        </fieldset>
      {:else if item?.kind === "privacy" && privacy}
        <PrivacySettings view={privacy} onrequest={changePrivacy} />
      {:else if item?.kind === "memory"}
        <label class="check">
          <input
            type="checkbox"
            checked={settings.memory}
            onchange={(e) => setSettings(settings, { memory: e.currentTarget.checked })}
          />
          <span>
            Remember across chats
            <span class="hint">
              When this setting is off, new chats start without the memory,
              and your agent adds nothing to the memory. The memory stays
              until you clear it.
            </span>
          </span>
        </label>
        {#each views.homes.filter((home) => !removing(home)) as home (home.id)}
          {@const href = detailPath(`home/${home.id}`)}
          {@const opener = `memory-home-${home.id}`}
          <section class="part" aria-label={home.name}>
            <h2>{home.name}</h2>
            <HomeMemory {home} on={settings.memory}>
              {#snippet homeLink()}
                <a
                  class="home-link"
                  id={opener}
                  {href}
                  onclick={(e) => enterDetail(e, href, opener)}
                >
                  {home.state.kind === "unpaired"
                    ? `Pair with ${home.name}`
                    : `About ${home.name}`}
                </a>
              {/snippet}
            </HomeMemory>
          </section>
        {/each}
      {:else if item?.kind === "email"}
        <AccountEmail {account} edit={action === "edit"} />
      {:else if item?.kind === "password"}
        <AccountPassword {account} />
      {:else if item?.kind === "recovery_code"}
        <AccountRecovery {account} replace={action === "edit"} />
      {:else if item?.kind === "shared_links"}
        <SharedLinks {account} />
      {:else if item?.kind === "appearance"}
        <OptionList
          name="theme"
          options={THEMES}
          value={device.theme}
          onpick={(theme) => device.setTheme(theme)}
        />
      {:else if item?.kind === "send_with"}
        <OptionList
          name="send-with"
          options={sendKeys()}
          value={device.sendWith}
          onpick={(sendWith) => device.setSendWith(sendWith)}
        />
      {:else if item?.kind === "notifications"}
        <NotifySetting />
      {:else if item?.kind === "copies_of_files"}
        <fieldset
          class="choice"
          aria-label={title}
          aria-describedby={account.file_cache === "off"
            ? "kept-files-why"
            : "kept-files-why kept-files-room"}
        >
          <p class="hint" id="kept-files-why">
            Files you open on Cloud can be kept on this device, so that
            they open while Cloud sleeps. Choose how much room they may take.
          </p>
          <OptionList
            name="file-cache"
            options={FILE_CACHES}
            value={account.file_cache}
            onpick={(size) => dispatch({ kind: "set_file_cache", size })}
          />
          {#if account.file_cache !== "off"}
            <p class="hint" id="kept-files-room">
              When they need more, the files opened longest ago are removed first.
            </p>
          {/if}
        </fieldset>
      {:else if item?.kind === "keep_browser_unlocked"}
        <KeepUnlocked
          bind:keep={() => account.keep_unlocked ?? false,
            (keep) => dispatch({ kind: "keep_unlocked", keep })}
          hint="Otherwise, you enter your password each time this page loads."
        />
      {:else if item?.kind === "mac_download"}
        <MacApp class="muted small" />
      {:else if item?.kind === "verification"}
        <p class="hint">{VERIFICATION_INTRO}</p>
        <Verification verification={settings.verification} />
        <CloudKey />
      {:else}
        <p class="hint">This setting is unavailable.</p>
      {/if}
    </div>
  </div>
</div>

<style>
  .detail {
    height: 100%;
    overflow: auto;
  }

  .sheet {
    width: min(680px, calc(100% - 32px));
    margin: 0 auto;
    padding: var(--space-3) 0 var(--space-8);
  }

  header {
    margin-bottom: var(--space-3);
  }

  h1 {
    font-size: 1.5rem;
    overflow-wrap: anywhere;
  }

  h1:focus {
    outline: none;
  }

  .card {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  .card > :global(*) {
    min-width: 0;
  }

  .part {
    display: grid;
    gap: var(--space-3);
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
  }

  .choice {
    display: grid;
    gap: var(--space-2);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .choice legend {
    margin-bottom: var(--space-2);
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .check .hint {
    display: block;
  }

  .home-link {
    align-self: flex-start;
    font-size: var(--fs-sm);
  }

  @media (max-width: 639px) {
    .detail :global(:is(button, a.button, select, label.check, summary):not(.icon)) {
      min-height: 2.75rem;
    }

    .home-link {
      display: inline-flex;
      min-height: 2.75rem;
      align-items: center;
    }
  }
</style>
