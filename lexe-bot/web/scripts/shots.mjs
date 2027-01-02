// Usage: node scripts/shots.mjs <out> [name...]
//
// Deletes <out> and everything in it before taking screenshots. Use a
// dedicated directory. Omit names to capture all fake client scenarios
// and pages under Vite's dev server.
// Runs Chromium and WebKit at desktop and phone sizes in light and dark mode,
// then checks the screens of SMALL at the smallest phone's size, in light.
// Images go to <out>/<browser>/<size>-<theme>/<name>-<number>-<step>.png.
// <out>/report.txt lists the focused element for each image and flags
// pages that scroll horizontally.

import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { crc32, deflateSync } from "node:zlib";
import { chromium, webkit } from "playwright";
import { createServer } from "vite";

const BROWSERS = { chromium, webkit };
const SIZES = {
  desktop: { viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2 },
  phone: {
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 3,
    hasTouch: true,
    isMobile: true,
  },
};
/**
 * The smallest phone's window, whole, and with about the room that its
 * keyboard leaves.
 */
const SMALL_SIZES = {
  small: {
    ...SIZES.phone,
    viewport: { width: 320, height: 568 },
    deviceScaleFactor: 2,
  },
  keyboard: {
    ...SIZES.phone,
    viewport: { width: 320, height: 300 },
    deviceScaleFactor: 2,
  },
};
const THEMES = ["light", "dark"];
// The fake's photo of a mug, stored turned, with an EXIF orientation.
const MUG = new URL("../../client/src/fake/turned-mug.jpg", import.meta.url);
// A password strong enough for the core's check.
const PASSWORD = "violet quartz harbor ninety";

/**
 * Steps to capture after each scenario's first screenshot.
 * Use `shot(step)` for the current page or `shot(step, tab)` for another tab.
 */
const SCENARIOS = {
  signed_out: async () => {},
  invite_required: async ({ page, shot }) => {
    await page.getByRole("button", { name: "I have an invite code" }).click();
    await shot("has-invite");
    await signUp(page, PASSWORD, "new@example.com");
    await page.getByText(/needs .*invite/).waitFor();
    await shot("no-invite");
  },
  sign_up_unfinished: async ({ page, shot }) => {
    // The fake's wrong password is not the unfinished sign-up's.
    await signUp(page, "wrong password");
    await page.getByText("That isn't the password you chose").waitFor();
    await shot("wrong-password");
  },
  code_sign_up: async ({ page, shot }) => {
    // A new code clears the one typed.
    await page.getByLabel("Code", { exact: true }).fill("1111-2222");
    await page.getByRole("button", { name: "Send a new code" }).click();
    await page
      .locator(".code-form")
      .getByText("A new code is on its way.")
      .waitFor();
    await shot("sent-again");
  },
  code_sign_in: async ({ page, shot }) => {
    // The code screen stays while the sign-in goes on.
    await enterCode(page, "1234-5678");
    await shot("signing-in");
  },
  code_wrong: async () => {},
  code_spent: async ({ page, shot }) => {
    await enterCode(page, "1234-5678");
    await page.getByText("That code is wrong").waitFor();
    await shot("spent");
    await page.getByRole("button", { name: "Send a new code" }).click();
    await page
      .locator(".code-form")
      .getByText("A new code is on its way.")
      .waitFor();
    await shot("sent-again");
  },
  email_taken: async ({ page, shot }) => {
    await enterCode(page, "1234-5678");
    await page.getByText("Another account already uses that email").waitFor();
    await shot("taken");
  },
  signed_in: async (ctx) => {
    await drawer(ctx);
    await signOut(ctx);
  },
  // The opening's connect line gives way to the steps, for mail alone.
  first_chat: async ({ page, shot }) => {
    await page.getByRole("button", { name: /^Or connect your mail/ }).click();
    await page.locator(".steps").waitFor();
    await shot("connect");
  },
  first_chat_free: async () => {},
  // A turned photo and three pictures in a chat, the photo in the viewer,
  // and two pictures waiting in the composer.
  photos: async ({ page, size, shot }) => {
    if (size === "phone") {
      await page.getByRole("button", { name: "Chats and homes" }).click();
    }
    await page.getByRole("link", { name: "A mug for the office" }).click();
    await drawnImages(page, ".thumb img", 4);
    await shot("three");
    const mug = page.getByRole("button", { name: "Picture my-mug.jpg" });
    await mug.scrollIntoViewIfNeeded();
    await shot("one");

    await mug.click();
    const viewer = page.getByRole("dialog", { name: "my-mug.jpg" });
    await viewer.waitFor();
    await drawnImages(page, "dialog img", 1);
    await shot("viewer");
    await page.keyboard.press("Escape");
    await viewer.waitFor({ state: "hidden" });

    // The turned photo again, and a picture drawn here.
    const drawn = await page.evaluate(() => {
      const canvas = document.createElement("canvas");
      canvas.width = 640;
      canvas.height = 480;
      const context = canvas.getContext("2d");
      context.fillStyle = "#3b82c4";
      context.fillRect(0, 0, 640, 480);
      return canvas.toDataURL("image/png").split(",")[1];
    });
    await page.locator("input[type=file][multiple]").setInputFiles([
      { name: "mug.jpg", mimeType: "image/jpeg", buffer: await readFile(MUG) },
      {
        name: "sea.png",
        mimeType: "image/png",
        buffer: Buffer.from(drawn, "base64"),
      },
    ]);
    await drawnImages(page, ".tile img", 2);
    await page.getByText("Uploading").first().waitFor({ state: "detached" });
    await shot("composer");
  },
  sync_offline: (ctx) => sendUnsynced(ctx, "Offline, retrying"),
  sync_refused: (ctx) => sendUnsynced(ctx, "This device has stopped syncing"),
  cloud_start_failed: async (ctx) => {
    // The wake that sending starts waits for a new host, which fails to
    // start as the first did.
    const { page, shot } = ctx;
    await send(page, "Look at my notes");
    await page.getByText("Starting a new host").first().waitFor();
    await shot("booting");
    await page.getByText("Couldn't wake Cloud").waitFor({ timeout: 30_000 });
    await shot("failed");
    const chat = page.getByRole("main");
    await chat.getByRole("button", { name: "Try again" }).click();
    await page.getByText("Waking Cloud…", { exact: true }).waitFor();
    await shot("retrying");
    await drawer(ctx);
  },
  cloud_no_host: async (ctx) => {
    // The wake that sending starts is refused at once, as the first was.
    const { page, shot } = ctx;
    await send(page, "Look at my notes");
    await page.getByText("Couldn't wake Cloud").waitFor({ timeout: 30_000 });
    await shot("failed");
    await drawer(ctx);
  },
  home_unreachable: async (ctx) => {
    // The chat waits on Cloud, which no try reaches.
    const { page, shot } = ctx;
    await send(page, "Look at my notes");
    await page.getByRole("main").getByText("Can't reach Cloud").waitFor();
    await shot("sent");
    await drawer(ctx);
  },
  offer_waiting: (ctx) => offerCard(ctx, /To find Acme's invoice in your/),
  offer_adding: (ctx) => offerCard(ctx, /This adds mail/),
  sandbox_off_waiting: async (ctx) => {
    const { page, shot } = ctx;
    await drawer(ctx);
    await page.getByRole("link", { name: /This week's notes/ }).click();
    await page
      .getByText(/outside a sandbox, so the agent asks first/)
      .waitFor();
    await page.waitForTimeout(400);
    await shot("asks");
  },
  paying_press_waiting: async (ctx) => {
    const { page, shot } = ctx;
    await drawer(ctx);
    await page.getByRole("link", { name: /A USB-C cable/ }).click();
    await page.getByText(/This commits your money/).waitFor();
    await page.waitForTimeout(400);
    await shot("asks");
  },
  no_credit: async (ctx) => {
    // A new chat takes no message, and its button opens the amount to buy.
    const { page, shot } = ctx;
    const chat = page.getByRole("main");
    await chat.getByText("Your balance is 420 credits below zero.").waitFor();
    await shot("limit");
    await drawer(ctx);
    if (ctx.size === "phone") await page.keyboard.press("Escape");
    await chat.getByRole("link", { name: "Buy credits" }).click();
    await page.getByLabel("Amount").waitFor();
    await shot("buy");
  },
  routine_replied: drawer,
  bots,
  computer_deleted: async (ctx) => {
    const { page, shot } = ctx;
    await computerSetting(ctx, /computer was deleted on/);
    await go(page, "/");
    await page
      .getByText("Your plan has ended and your cloud computer is gone.")
      .waitFor();
    await shot("chat");
  },
  computer_deleted_active: (ctx) => computer(ctx, /computer was deleted on/),
  computer_new: (ctx) =>
    computer(ctx, /has a new computer, so files from before/),
  deleted_elsewhere: async ({ page, shot }) => {
    await page.getByText("This account was deleted.").waitFor();
    await shot("deleted");
  },
  free_day_left: freeChat,
  free_day_spent: freeChat,
  free_door: freeChat,
  free_trial: freeChat,
  free_computer_spent: freeChat,
  browser_hand_over: liveView,
  // A name the fake lacks, for which the page lists those it has.
  no_such_scenario: async () => {},
};

/**
 * Additional pages to capture, with their scenario and path.
 * Set `splash` to capture a loading screen that shows specific text.
 */
const PAGES = {
  credits: { scenario: "signed_in", path: "/credits", show: loadMore },
  credits_out: { scenario: "no_credit", path: "/credits", show: () => {} },
  credits_fail: { scenario: "credits_fail", path: "/credits", show: failTwice },
  plan_none: { scenario: "plan_none", path: "/credits", show: () => {} },
  plan_used_up: { scenario: "plan_used_up", path: "/credits", show: () => {} },
  plan_lapsed: { scenario: "plan_lapsed", path: "/credits", show: () => {} },
  plan_cancelled: {
    scenario: "plan_cancelled",
    path: "/credits",
    show: () => {},
  },
  plan_comped: { scenario: "plan_comped", path: "/credits", show: () => {} },
  free_day_left_credits: {
    scenario: "free_day_left",
    path: "/credits",
    show: () => {},
  },
  free_day_spent_credits: {
    scenario: "free_day_spent",
    path: "/credits",
    show: () => {},
  },
  free_door_credits: {
    scenario: "free_door",
    path: "/credits",
    show: () => {},
  },
  free_trial_credits: {
    scenario: "free_trial",
    path: "/credits",
    show: () => {},
  },
  free_computer_spent_credits: {
    scenario: "free_computer_spent",
    path: "/credits",
    show: () => {},
  },
  free_stop: { scenario: "free_day_left", path: "/", show: freeStop },
  free_models: { scenario: "free_day_left", path: "/", show: modelMenu },
  plan_portal: { scenario: "signed_in", path: "/credits", show: portal },
  search: { scenario: "signed_in", path: "/", show: search },
  // A new chat past the first, whose suggestions lead with mail's.
  second_chat: { scenario: "mail_connected", path: "/", show: () => {} },
  checkout_paid: {
    scenario: "checkout_paid",
    path: "/credits",
    show: payThenTopUp,
  },
  checkout_fails: {
    scenario: "checkout_fails",
    path: "/credits",
    show: (ctx) => startPlan(ctx, () => ctx.page.getByRole("alert"), "failed"),
  },
  checkout_expires: {
    scenario: "checkout_expires",
    path: "/credits",
    show: (ctx) =>
      startPlan(ctx, () => ctx.page.getByText("expired"), "expired"),
  },
  checkout_done: {
    scenario: "signed_in",
    path: "/checkout/done",
    show: () => {},
  },
  deposit_kept: {
    scenario: "deposit_kept",
    path: "/routines",
    show: away,
  },
  deposit_earlier: {
    scenario: "deposit_earlier",
    path: "/routines",
    show: away,
  },
  deposit_failed: {
    scenario: "deposit_failed",
    path: "/routines",
    show: waits,
  },
  levels: { scenario: "signed_in", path: "/", show: levels },
  verification: {
    scenario: "signed_in",
    path: "/settings?detail=verification",
    show: async ({ page, shot }) => {
      const section = page.getByRole("main");
      const measurements = section.getByText("Measurements", { exact: true });
      await measurements.first().click();
      const heading = (name) =>
        section.getByRole("heading", {
          name,
          exact: true,
        });
      await heading("Cloud").scrollIntoViewIfNeeded();
      await shot("hosts");
      // The cloud home's report, from the fake's: the models' measurements
      // and web search's are the last two lists.
      await measurements.nth(-2).click();
      await measurements.last().click();
      await heading("The models").scrollIntoViewIfNeeded();
      await shot("models");
      await heading("Web search").scrollIntoViewIfNeeded();
      await shot("search");
      await section.getByText("What this app trusts").click();
      await heading("Check for yourself").scrollIntoViewIfNeeded();
      await shot("yourself");
    },
  },
  sandbox_in_force: {
    scenario: "sandbox_in_force",
    path: "/settings",
    show: (ctx) => sandbox(ctx, /in a sandbox/),
  },
  sandbox_off: {
    scenario: "sandbox_off",
    path: "/settings",
    show: async (ctx) => {
      await sandbox(ctx, /without a sandbox, so it asks/);
      await ctx.page
        .getByRole("link", { name: "Settings", exact: true })
        .click();
      await ctx.page.locator("#approval").click();
      await ctx.page
        .getByRole("group", { name: "Before the agent changes things" })
        .getByLabel("Go ahead without asking")
        .check();
      const asking = ctx.page.getByText(/still ask/);
      await asking.scrollIntoViewIfNeeded();
      await ctx.shot("auto");
    },
  },
  secrets_kept: {
    scenario: "secrets_kept",
    path: "/settings",
    show: async ({ page, shot }) => {
      await openHomeSetting(page, "Cloud");
      const secrets = page.locator(".secrets");
      await secrets.scrollIntoViewIfNeeded();
      await shot("list");
      await secrets.getByRole("button", { name: "Add a secret" }).click();
      // A made-up name and site, and never a value.
      await secrets.getByLabel("Name", { exact: true }).fill("bank-password");
      const pageUse = secrets.getByLabel("Typed into a page");
      await pageUse.check();
      await secrets
        .getByLabel("Sites, one per line")
        .fill("login.bank.example");
      // The uses and the sites at the centre, all a phone has room for.
      await pageUse.evaluate((e) => e.scrollIntoView({ block: "center" }));
      await shot("form");
    },
  },
  secret_typed: {
    scenario: "secrets_kept",
    path: "/",
    show: async ({ page, size, shot }) => {
      if (size === "phone") {
        await page.getByRole("button", { name: "Chats and homes" }).click();
      }
      await page.getByRole("link", { name: "Signing in to the shop" }).click();
      await page.getByRole("button", { name: "2 steps" }).click();
      const title = page.getByText("Typed a secret into");
      await title.waitFor();
      await title.scrollIntoViewIfNeeded();
      await shot("card");
    },
  },
  unreachable_settings: {
    scenario: "home_unreachable",
    path: "/settings",
    show: async ({ page, shot }) => {
      const main = page.getByRole("main");
      const homes = main.getByRole("heading", { name: "Homes" });
      await homes.scrollIntoViewIfNeeded();
      await shot("homes");
    },
  },
  unreachable_files: {
    scenario: "home_unreachable",
    path: "/files",
    show: () => {},
  },
  routine_waits: {
    scenario: "routine_waits",
    path: "/routines",
    show: waitingChat,
  },
  routine_missed: {
    scenario: "routine_missed",
    path: "/routines",
    show: drawer,
  },
  wallet_options: {
    scenario: "signed_in",
    path: "/credits",
    show: walletOptions,
  },
  wallet_lexe: {
    scenario: "connect_expires",
    path: "/credits",
    show: (ctx) => connectWallet(ctx, "Lexe", "Scan with the Lexe app"),
  },
  connect_rejected: {
    scenario: "connect_rejected",
    path: "/credits",
    show: (ctx) =>
      connectWallet(ctx, "Alby Go", "Your wallet declined the request."),
  },
  connect_expires: {
    scenario: "connect_expires",
    path: "/credits",
    show: (ctx) => connectWallet(ctx, "Lexe", /^The request timed out/),
  },
  wallet_connected: {
    scenario: "wallet_connected",
    path: "/credits",
    show: walletCard,
  },
  wallet_retrying: {
    scenario: "wallet_retrying",
    path: "/credits",
    show: walletCard,
  },
  wallet_revoked: {
    scenario: "wallet_revoked",
    path: "/credits",
    show: walletCard,
  },
  wallet_expired: {
    scenario: "wallet_expired",
    path: "/credits",
    show: walletCard,
  },
  wallets_off: { scenario: "no_credit", path: "/credits", show: () => {} },
  wallet_charge_slow: {
    scenario: "wallet_charge_slow",
    path: "/credits",
    show: async (ctx) => {
      await planFromWallet(ctx, "Charging your wallet…", "charging");
      await waitShot(ctx, /^Paid\./, "paid");
    },
  },
  wallet_charge_fails: {
    scenario: "wallet_charge_fails",
    path: "/credits",
    show: async (ctx) => {
      await planFromWallet(ctx, "Charging your wallet…", "charging");
      await waitShot(
        ctx,
        "Your $25 payment from Lexe didn't go through.",
        "failed",
      );
    },
  },
  invoice_paid: {
    scenario: "invoice_paid",
    path: "/credits",
    show: async (ctx) => {
      await askInvoice(ctx);
      await waitShot(
        ctx,
        "Pay this invoice from any Lightning wallet.",
        "invoice",
      );
      await waitShot(ctx, /^Paid\./, "paid");
    },
  },
  invoice_expires: {
    scenario: "invoice_expires",
    path: "/credits",
    show: async (ctx) => {
      await askInvoice(ctx);
      await waitShot(ctx, "This invoice expired unpaid.", "expired");
    },
  },
  top_up_methods: {
    scenario: "wallet_connected",
    path: "/credits",
    show: async (ctx) => {
      await ctx.page
        .getByRole("button", { name: "Buy extra credits", exact: true })
        .click();
      await waitShot(ctx, "Pay an invoice", "form");
    },
  },
  plan_wallet_instead: {
    scenario: "signed_in",
    path: "/credits",
    show: async (ctx) => {
      // From the card, which pays for the plan, to the wallet.
      const plan = await planAfterConnect(ctx);
      await plan.getByRole("button", { name: "Change" }).click();
      await plan.getByRole("radio", { name: /^Lexe/ }).check();
      await ctx.shot("plan");
      await plan.getByRole("button", { name: "Use Lexe" }).click();
      await waitShot(ctx, "Payment method changed", "changed");
    },
  },
  plan_wallet_renews: {
    scenario: "plan_comped",
    path: "/credits",
    show: async (ctx) => {
      // The wallet is the plan's only method, which the switch has renew it.
      const plan = await planAfterConnect(ctx);
      const renew = plan.getByRole("switch", { name: "Renew automatically" });
      await renew.scrollIntoViewIfNeeded();
      await ctx.shot("plan");
      await renew.click();
      await plan.getByText(/^Lexe pays /).waitFor();
      await ctx.shot("renews");
    },
  },
  wallet_return: {
    scenario: "signed_in",
    path: "/connect/nwc/return?flow=fake-1&pubkey=ab&relay=wss://r.invalid",
    splash: "Connecting your wallet",
    show: async (ctx) => {
      const disconnect = ctx.page.getByRole("button", { name: "Disconnect" });
      await disconnect.waitFor({ timeout: 15_000 });
      await walletCard(ctx);
    },
  },
  wallet_page_return: {
    scenario: "signed_in",
    path: "/credits",
    show: (ctx) => pageReturn(ctx, { closes: true }),
  },
  wallet_handed_back: {
    scenario: "signed_in",
    path: "/credits",
    show: (ctx) => pageReturn(ctx, { closes: false }),
  },
  wallet_return_signed_out: {
    scenario: "signed_out",
    path: "/connect/nwc/return?flow=fake-1&pubkey=ab&relay=wss://r.invalid",
    splash: "Connecting your wallet",
    show: () => {},
  },
  delete_entry: {
    scenario: "signed_in",
    path: "/settings",
    show: async ({ page, shot }) => {
      const entry = deleteButton(page);
      await entry.scrollIntoViewIfNeeded();
      await shot("entry");
    },
  },
  delete_signed_in: {
    scenario: "signed_in",
    path: "/settings",
    show: openDeletion,
  },
  delete_wallet: {
    scenario: "wallet_connected",
    path: "/settings",
    show: openDeletion,
  },
  delete_nothing_paid: {
    scenario: "plan_none",
    path: "/settings",
    show: async (ctx) => {
      await spendCredit(ctx.page);
      await openDeletion(ctx);
    },
  },
  delete_wrong_password: {
    scenario: "signed_in",
    path: "/settings",
    show: (ctx) => deleteWith(ctx, "wrong password", "Wrong password"),
  },
  delete_payment_pending: {
    scenario: "delete_payment_pending",
    path: "/settings",
    show: (ctx) => deleteWith(ctx, PASSWORD, /^A payment is under way/),
  },
  delete_done: {
    scenario: "signed_in",
    path: "/settings",
    show: (ctx) => deleteWith(ctx, PASSWORD, "Your account was deleted."),
  },
  delete_other_tab: {
    scenario: "signed_in",
    path: "/settings",
    show: deleteInOtherTab,
  },
  sign_up_forms: {
    scenario: "signed_out",
    path: "/",
    show: async ({ page, shot }) => {
      // An address the core refuses, by its field.
      await signUp(page, PASSWORD, "not an address");
      await page.getByText("That doesn't look like an email address").waitFor();
      await shot("bad-email");
      await page
        .getByRole("button", { name: "Sign up without an email" })
        .click();
      await shot("no-email");
    },
  },
  sign_up_email: {
    scenario: "signed_out",
    path: "/",
    show: async ({ page, shot }) => {
      await signUp(page, PASSWORD, "new@example.com");
      await page.getByText("Check your email").waitFor();
      await shot("code");
      await enterCode(page, "1111-2222");
      await page.getByText("That code is wrong or has expired.").waitFor();
      await shot("wrong");
      await enterCode(page, "1234 5678");
      await shot("entering");
      await page.getByText("Save your recovery code").waitFor();
      await shot("recovery-code");
    },
  },
  use_another_email: {
    scenario: "signed_out",
    path: "/",
    show: async ({ page, shot }) => {
      await signUp(page, PASSWORD, "new@example.com");
      await page.getByRole("button", { name: "Use another email" }).click();
      await page.getByRole("button", { name: "Continue" }).waitFor();
      await shot("form");
    },
  },
  sign_in_email: {
    scenario: "signed_out",
    path: "/sign-in",
    show: async ({ page, shot }) => {
      await page.getByLabel("Email or account number").fill("user@example.com");
      await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
      await page.getByRole("button", { name: "Sign in" }).click();
      await page.getByText("Check your email").waitFor();
      await shot("code");
      await page.getByRole("button", { name: "Back" }).click();
      await page.getByRole("button", { name: "Sign in" }).waitFor();
      await shot("back");
    },
  },
  recover: { scenario: "signed_out", path: "/recover", show: () => {} },
  waitlist_join: {
    scenario: "invite_required",
    path: "/waitlist",
    show: async ({ page, shot }) => {
      await page.getByLabel("Email", { exact: true }).fill("new@example.com");
      await page.getByRole("button", { name: "Join", exact: true }).click();
      await page.getByText(/link in the mail works for an hour/).waitFor();
      await shot("mailed");
    },
  },
  waitlist_open: {
    scenario: "signed_out",
    path: "/waitlist",
    show: async ({ page, shot }) => {
      await page.getByLabel("Email", { exact: true }).fill("new@example.com");
      await page.getByRole("button", { name: "Join", exact: true }).click();
      await page.getByText("Sign-up is open").waitFor();
      await shot("open");
    },
  },
  waitlist_confirm: {
    scenario: "invite_required",
    path: "/waitlist/confirm#confirm",
    show: () => {},
  },
  waitlist_confirm_gone: {
    scenario: "invite_required",
    path: "/waitlist/confirm#lapsed",
    show: () => {},
  },
  waitlist_leave: {
    scenario: "invite_required",
    path: "/waitlist/leave#leave",
    show: () => {},
  },
  invite_link: {
    scenario: "invite_required",
    path: "/sign-up#lexe-friends",
    show: () => {},
  },
  email_none: {
    scenario: "email_none",
    path: "/settings",
    show: async (ctx) => {
      const { page, shot } = ctx;
      const dialog = await openEmail(ctx, "Add email", "add");
      await sendCode(dialog, "nope");
      await dialog
        .getByText("That doesn't look like an email address")
        .waitFor();
      await shot("bad-email");
      await sendCode(dialog, "new@example.com");
      await shot("sending");
      await dialog.getByText("Enter the code we sent to").waitFor();
      await shot("code");
      await confirmCode(dialog, "1111-2222");
      await dialog.getByText("That code is wrong").waitFor();
      await shot("wrong-code");
      await confirmCode(dialog, "1234-5678");
      await dialog.waitFor({ state: "detached" });
      await page.getByText("new@example.com", { exact: true }).waitFor();
      await shot("added");
    },
  },
  email_adding: {
    scenario: "email_adding",
    path: "/settings?detail=email",
    show: () => {},
  },
  email_changing: {
    scenario: "email_changing",
    path: "/settings?detail=email",
    show: async ({ page, shot }) => {
      const dialog = page.locator("dialog");
      await dialog.getByRole("button", { name: "Cancel" }).click();
      await dialog.waitFor({ state: "detached" });
      await shot("row");
      await page.getByRole("button", { name: "Remove email" }).click();
      await removeEmail(page);
      await page.getByRole("button", { name: "Add email" }).waitFor();
      await shot("removed");
    },
  },
  email_refused: {
    scenario: "email_refused",
    path: "/settings",
    show: async (ctx) => {
      const { page, shot } = ctx;
      const dialog = await openEmail(ctx, "Change email", "change");
      await sendCode(dialog, "new@example.com");
      await dialog.getByText("Too many codes").waitFor();
      await shot("refused");
      await dialog.getByRole("button", { name: "Cancel" }).click();
      await page.getByRole("button", { name: "Remove email" }).click();
      await shot("remove");
      await removeEmail(page);
      await shot("removing");
      await page.locator("dialog").getByText("Can't reach").waitFor();
      await shot("remove-refused");
    },
  },
  email_undeliverable: {
    scenario: "email_undeliverable",
    path: "/settings",
    show: async (ctx) => {
      const { page, shot } = ctx;
      const dialog = await openEmail(ctx, "Change email", "change");
      await sendCode(dialog, "new@example.com");
      await confirmCode(dialog, "1234-5678");
      await dialog.waitFor({ state: "detached" });
      await page.getByText("new@example.com").waitFor();
      await shot("changed");
    },
  },
  email_taken_settings: {
    scenario: "email_taken",
    path: "/",
    show: async (ctx) => {
      // Signed up without an email, then an address taken by its code.
      const { page, size } = ctx;
      await page.getByRole("button", { name: "Use another email" }).click();
      await signUp(page, PASSWORD);
      await page.getByText("I saved my recovery code").click();
      await page.getByRole("button", { name: "Continue" }).click();
      if (size === "phone") {
        await page.getByRole("button", { name: "Chats and homes" }).click();
      }
      await page.getByRole("button", { name: "Account" }).click();
      await page.getByRole("menuitem", { name: "Settings" }).click();
      const dialog = await openEmail(ctx, "Add email", "add");
      await sendCode(dialog, "taken@example.com");
      await confirmCode(dialog, "1234-5678");
      await dialog
        .getByText("Another account already uses that email")
        .waitFor();
      await ctx.shot("taken");
    },
  },
  recovery_code: {
    scenario: "signed_out",
    path: "/",
    show: async ({ page, shot }) => {
      await signUp(page, PASSWORD);
      await page.getByText("Save your recovery code").waitFor();
      await selectNumber(page.locator("dd .account-number"));
      await shot("selected");
    },
  },
  account_number: {
    scenario: "signed_in",
    path: "/settings",
    show: async ({ page, shot }) => {
      await selectNumber(page.locator("#account_number .account-number"));
      await shot("settings");
      await page.getByRole("button", { name: "Lock", exact: true }).click();
      await page.getByText("Unlock lexe.bot").waitFor();
      await selectNumber(page.locator(".lead .account-number"));
      await shot("locked");
    },
  },
  remove_home: {
    scenario: "signed_in",
    path: "/settings",
    show: (ctx) => removeHome(ctx, { fails: false }),
  },
  remove_home_fails: {
    scenario: "delete_fails",
    path: "/settings",
    show: (ctx) => removeHome(ctx, { fails: true }),
  },
  memory: { scenario: "signed_in", path: "/", show: memory },
  footnotes: { scenario: "signed_in", path: "/", show: footnotes },
  math: { scenario: "signed_in", path: "/", show: math },
  question: { scenario: "signed_in", path: "/", show: question },
  pictures: { scenario: "signed_in", path: "/", show: pictures },
  products: { scenario: "signed_in", path: "/", show: products },
  places: { scenario: "signed_in", path: "/", show: places },
  order: { scenario: "signed_in", path: "/", show: order },
  export: { scenario: "signed_in", path: "/", show: exportChat },
  steps: { scenario: "signed_in", path: "/", show: steps },
  feedback: { scenario: "signed_in", path: "/", show: feedback },
  feedback_fails: {
    scenario: "sync_offline",
    path: "/",
    show: feedbackFails,
  },
  cost: { scenario: "signed_in", path: "/", show: cost },
  connectors: {
    scenario: "connectors_connected",
    path: "/settings",
    show: connectors,
  },
  connector_allowed: {
    scenario: "connector_call_waiting",
    path: "/",
    show: connectorAllowed,
  },
  debug: { scenario: "signed_in", path: "/settings", show: debug },
};

/**
 * Screens at SMALL_SIZES, each failing where a person couldn't see or reach
 * what it is about.
 */
const SMALL = {
  small_signing_up: {
    scenario: "signed_out",
    path: "/",
    show: async ({ page, shot }) => {
      await signUp(page, PASSWORD);
      await inView(page.locator(".progress .now"));
      await inView(page.locator(".progress li").last());
      await shot("steps");
    },
  },
  small_invite_refused: {
    scenario: "invite_required",
    path: "/",
    show: async ({ page, shot }) => {
      await page.getByRole("button", { name: "I have an invite code" }).click();
      await signUp(page, PASSWORD);
      await inView(page.getByText(/needs .*invite/));
      await shot("refused");
    },
  },
  small_sign_up_refused: {
    scenario: "signed_out",
    path: "/",
    show: async ({ page, shot }) => {
      await signUp(page, "password");
      await inView(page.getByText("Password must be at least"));
      await shot("weak");
      await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
      await page.getByRole("button", { name: "Create account" }).click();
      await inView(page.getByText("The passwords don't match."));
      await shot("mismatch");
    },
  },
  small_sign_in_refused: {
    scenario: "signed_out",
    path: "/sign-in",
    show: async ({ page, shot }) => {
      await page.getByLabel("Email or account number").fill("1234");
      await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
      const submit = page.getByRole("button", { name: "Sign in" });
      await submit.click();
      const reason = page.getByText("Not a 10-digit account number");
      await inView(reason);
      await shot("refused");
      // The same again.
      await submit.click();
      await inView(reason);
    },
  },
  small_recover_refused: {
    scenario: "signed_out",
    path: "/recover",
    show: async ({ page, shot }) => {
      await page.getByLabel("Recovery code").fill("nope");
      for (const name of ["New password", "Confirm password"]) {
        await page.getByLabel(name, { exact: true }).fill(PASSWORD);
      }
      await page.getByRole("button", { name: "Recover account" }).click();
      await inView(page.getByText("That isn't a recovery code"));
      await shot("refused");
    },
  },
  small_unlock_refused: {
    scenario: "signed_in",
    path: "/",
    show: async ({ page, shot }) => {
      await openList(page);
      await page.getByRole("button", { name: "Account" }).click();
      await page.getByRole("menuitem", { name: "Lock" }).click();
      await page.getByLabel("Password", { exact: true }).fill("wrong password");
      await page.getByRole("button", { name: "Unlock" }).click();
      await inView(page.getByText("Wrong password"));
      await shot("refused");
    },
  },
  small_password_refused: {
    scenario: "signed_in",
    path: "/settings?detail=password",
    show: async ({ page, shot }) => {
      const change = page
        .getByRole("main")
        .getByRole("button", { name: "Change password" });
      const type = (label, password) =>
        page.getByLabel(label, { exact: true }).fill(password);
      await change.click();
      await type("Current password", "wrong password");
      await type("New password", PASSWORD);
      await type("Confirm new password", "another");
      await change.click();
      await inView(page.getByText("The passwords don't match."));
      await shot("mismatch");
      await type("Confirm new password", PASSWORD);
      await change.click();
      await inView(page.getByText("Wrong password"));
      await shot("wrong");
    },
  },
  small_name: {
    scenario: "signed_in",
    path: "/settings?detail=name",
    show: async ({ page, shot }) => {
      const field = page.getByPlaceholder("What should your agent call you?");
      await field.waitFor();
      const end = await field.evaluate((e) => getComputedStyle(e).textOverflow);
      if (end !== "ellipsis") throw new Error("The field's words are cut");
      await shot("field");
    },
  },
  small_edit: {
    scenario: "signed_in",
    path: "/",
    show: async ({ page, shot }) => {
      // The keyboard opens as the edit takes the focus.
      const { width, height } = page.viewportSize();
      await page.setViewportSize({ width, height: 568 });
      await openChat(page, "Three days in Lisbon");
      const message = page
        .getByRole("region", { name: "Messages" })
        .locator(".user")
        .last();
      await message.click();
      await message.getByRole("button", { name: "Edit message" }).click();
      const box = page.getByLabel("Edit message");
      await box.waitFor();
      await page.setViewportSize({ width, height });
      const form = page.locator("form.edit");
      await inView(form.getByRole("button", { name: "Send" }));
      await shot("opened");
      await box.fill("Plan three days in Lisbon in March.\n".repeat(20));
      await inView(form.getByRole("button", { name: "Cancel" }));
      await inView(form.getByRole("button", { name: "Send" }));
      await shot("long");
    },
  },
  small_compose: {
    scenario: "signed_in",
    path: "/",
    show: async ({ page, shot }) => {
      await openChat(page, "Three days in Lisbon");
      for (const name of ["Chats and homes", "Rename chat"]) {
        const button = page.getByRole("button", { name });
        const { width, height } = await button.boundingBox();
        if (width < height) throw new Error(`"${name}" is narrowed`);
      }
      const text = "Plan three days in Lisbon in March, please.\n".repeat(20);
      await page.locator("#composer-text").fill(text);
      await inView(page.getByRole("button", { name: "Send" }));
      await shot("long");
      await page.getByRole("button", { name: /^Reasoning effort:/ }).click();
      await everyItem(page);
      // The page hasn't moved sideways for it.
      const moved = await page.evaluate(() => visualViewport.offsetLeft);
      if (moved) throw new Error(`The page moved by ${moved}px`);
      await shot("effort");
    },
  },
  small_sync_refused: {
    scenario: "sync_refused",
    path: "/",
    show: async ({ page, shot }) => {
      await send(page, "Look at my notes");
      const messages = page.getByRole("region", { name: "Messages" });
      await inView(messages.getByText("This device has stopped syncing"));
      await inView(page.getByRole("button", { name: "Chat actions" }));
      await shot("sent");
    },
  },
  small_chat_menus: {
    scenario: "chat_snapshots",
    path: "/",
    show: async ({ page, shot }) => {
      const title = "Saturday river walk";
      await openChat(page, title);
      await page.getByRole("button", { name: "Chat actions" }).click();
      await everyItem(page);
      await shot("chat");
      await page.keyboard.press("Escape");
      await openList(page);
      await page.getByRole("button", { name: `More for ${title}` }).click();
      await everyItem(page);
      await shot("row");
    },
  },
  small_drawer: {
    scenario: "home_halted",
    path: "/",
    show: async ({ page, shot }) => {
      await openList(page);
      const drawer = page.locator(".drawer");
      for (const name of ["Routines", "Files", "Credits"]) {
        const row = drawer.getByRole("link", { name, exact: true });
        const { height } = await row.boundingBox();
        if (height < 36) throw new Error(`"${name}" is ${height}px tall`);
      }
      const halted = drawer.getByText("Cloud stopped to keep your chats safe");
      await halted.scrollIntoViewIfNeeded();
      await inView(halted);
      await inView(drawer.getByRole("button", { name: /desktop/i }));
      await shot("halted");
    },
  },
  small_order: {
    scenario: "signed_in",
    path: "/",
    show: async ({ page, shot }) => {
      await send(page, "Where is my order?");
      const step = page.locator(".order .steps li").last();
      await step.waitFor();
      const lines = await step.evaluate((e) => {
        const range = document.createRange();
        range.selectNodeContents(e.lastChild);
        return new Set([...range.getClientRects()].map(({ top }) => top)).size;
      });
      if (lines > 1) throw new Error('"Delivered" is broken in two');
      await step.scrollIntoViewIfNeeded();
      await shot("steps");
    },
  },
  // With the text at twice its size, what a person types still goes, and a
  // dialog's buttons are all there.
  small_double: {
    scenario: "signed_in",
    path: "/",
    sizes: ["small"],
    show: async ({ page, shot }) => {
      await page.addStyleTag({ content: "html { font-size: 200% }" });
      await page.locator("#composer-text").fill("Look at my notes");
      await page
        .getByRole("button", { name: "Send" })
        .click({ trial: true, timeout: 10_000 });
      await shot("composer");
      await openList(page);
      await page.getByRole("button", { name: "Account" }).click();
      await page.getByRole("menuitem", { name: "Sign out" }).click();
      const dialog = page.getByRole("dialog");
      for (const name of ["Cancel", "Sign out"]) {
        const button = dialog.getByRole("button", { name });
        await button.scrollIntoViewIfNeeded();
        await inView(button);
      }
      await shot("dialog");
    },
  },
};

/**
 * Waits until `target` is whole in the window as it stands, with nothing over
 * it.
 */
async function inView(target) {
  await target.waitFor();
  const seen = (e) => {
    const { left, right, top, bottom } = e.getBoundingClientRect();
    const [x, y] = [(left + right) / 2, (top + bottom) / 2];
    return [
      [x, top + 1],
      [x, bottom - 1],
      [left + 1, y],
      [right - 1, y],
    ].every(([x, y]) => e.contains(document.elementFromPoint(x, y)));
  };
  const element = await target.elementHandle();
  try {
    await target.page().waitForFunction(seen, element, { timeout: 10_000 });
  } catch {
    const box = JSON.stringify(await target.boundingBox());
    throw new Error(`Not whole in view: ${target}, at ${box}`);
  }
}

/** Waits for the open menu, and for each of its items as it scrolls to it. */
async function everyItem(page) {
  await page.getByRole("menu").waitFor();
  for (const item of await page.locator("[role^=menuitem]").all()) {
    await item.scrollIntoViewIfNeeded();
    await inView(item);
  }
}

/** Opens the drawer on a phone. */
async function openList(page) {
  await page.getByRole("button", { name: "Chats and homes" }).click();
  await page.getByRole("link", { name: "New chat" }).waitFor();
}

/** Opens the chat named `title` from the drawer on a phone. */
async function openChat(page, title) {
  await openList(page);
  await page.getByRole("link", { name: title }).click();
  await page.getByRole("button", { name: "Chat actions" }).waitFor();
}

/**
 * Settings' foot, whose version line's five clicks open the Debug page, and
 * the opening that its first entry shows again.
 */
async function debug({ page, shot }) {
  const line = page.locator(".version");
  await line.scrollIntoViewIfNeeded();
  await shot("foot");
  for (let i = 0; i < 5; i++) await line.click();
  await page.getByRole("heading", { name: "Debug" }).waitFor();
  await shot("page");
  await page.getByRole("button", { name: "Show the first chat again" }).click();
  await page.locator(".opening").waitFor();
  await shot("opening");
}

/** Reads the credit history's next page, from the end of its first. */
async function loadMore({ page, shot }) {
  await openCreditDetails(page, "Activity");
  const more = page.getByRole("button", { name: "Load more" });
  await more.scrollIntoViewIfNeeded();
  await shot("end");
  const rows = await page.locator(".entry").count();
  await more.click();
  await page.waitForFunction(
    (rows) => document.querySelectorAll(".entry").length > rows,
    rows,
  );
  await shot("more");
}

/**
 * Fails the first page and then the next, each once: with no rows, then with
 * the rows kept; "Try again" reads each.
 */
async function failTwice({ page, shot }) {
  await openCreditDetails(page, "Activity");
  const retry = page.getByRole("button", { name: "Try again" });
  await retry.waitFor();
  await shot("failed");
  await retry.click();
  // The first shows the page's other entries; the second reads the next.
  const more = page.getByRole("button", { name: "Load more" });
  await more.click();
  await more.click();
  await retry.scrollIntoViewIfNeeded();
  await shot("more-failed");
  await retry.click();
  await more.waitFor();
  await shot("more");
}

/** Settings' "While you're away": what lexe.cloud holds of the key. */
async function away({ page, shot }) {
  const block = page.getByRole("region", { name: "While you're away" });
  await block.scrollIntoViewIfNeeded();
  await shot("away");
}

/**
 * The bots: in the sidebar, which a desktop's first screen shows, on the Bots
 * page, and on Morning brief's, whose routine waits for the person. Then
 * the dialogs that make a chat a bot and a bot a chat again, and a new
 * bot's first screen.
 */
async function bots(ctx) {
  const { page, size, shot } = ctx;
  const main = page.getByRole("main");
  const dialog = page.locator("dialog");
  const openDrawer = async () => {
    if (size !== "phone") return;
    await page.getByRole("button", { name: "Chats and homes" }).click();
    await page.waitForTimeout(400);
  };
  await drawer(ctx);
  await page.getByRole("link", { name: "Bots", exact: true }).click();
  await main.getByRole("heading", { name: "All bots" }).waitFor();
  await page.waitForTimeout(400);
  await shot("bots-page");

  await main.getByRole("link", { name: /^Morning brief/ }).click();
  await main.getByRole("link", { name: /^Waiting for you since/ }).waitFor();
  await shot("bot-page");
  await main.getByRole("button", { name: "Make it a chat again" }).click();
  await dialog.getByText("Its routine is deleted too.").waitFor();
  await shot("chat-again");
  await dialog.getByRole("button", { name: "Cancel" }).click();

  await openDrawer();
  await page.getByRole("link", { name: "Three days in Lisbon" }).click();
  await main.getByText("Day 1").first().waitFor();
  await page.getByRole("button", { name: "Chat actions" }).click();
  await page.getByRole("menuitem", { name: "Make this a bot" }).click();
  await dialog.getByRole("heading", { name: "Make this a bot" }).waitFor();
  await shot("make-a-bot");
  await dialog.getByRole("button", { name: "Cancel" }).click();

  await openDrawer();
  await page.getByRole("button", { name: "New bot" }).click();
  await dialog.getByLabel("Name", { exact: true }).fill("Plants");
  await dialog.getByRole("button", { name: "Start" }).click();
  await main.getByText("New bot: Plants").waitFor();
  await page.waitForTimeout(400);
  await shot("new-bot");
}

/** Goes to `path` without a page load, which would start the fake again. */
async function go(page, path) {
  await page.evaluate((path) => {
    history.pushState(null, "", path);
    dispatchEvent(new PopStateEvent("popstate"));
  }, path);
}

/** Adds a routine on Cloud, which the page shows waiting for a device. */
async function addRoutine(page) {
  await page.getByLabel("Message to the agent").fill("Water the plants");
  await page.getByRole("button", { name: "Add routine" }).click();
  await page.getByText(/waits for one of your devices/).waitFor();
}

/** A routine on Cloud, whose key lexe.cloud doesn't keep, waits. */
async function waits(ctx) {
  const { page, shot } = ctx;
  await away(ctx);
  await go(page, "/routines");
  await addRoutine(page);
  await page
    .getByText(/waits for one of your devices/)
    .scrollIntoViewIfNeeded();
  await shot("routine");
}

/** The chat whose routine run waits for you: in the list, then open. */
async function waitingChat(ctx) {
  const { page, shot } = ctx;
  await drawer(ctx);
  await page.getByRole("link", { name: /Today's date/ }).click();
  await page.getByRole("button", { name: "Allow", exact: true }).waitFor();
  await page.waitForTimeout(400);
  await shot("chat");
}

/** Opens a named home's Settings detail. */
async function openHomeSetting(page, name) {
  await page
    .getByRole("region", { name: "Homes" })
    .getByRole("link", { name: new RegExp(`^${name}\\b`) })
    .click();
}

/** The laptop's detail in Settings, with what its sandbox `line` says. */
async function sandbox({ page, shot }, line) {
  await openHomeSetting(page, "Work laptop");
  const said = page.getByText(line);
  await said.scrollIntoViewIfNeeded();
  await shot("home");
}

/** What `computerSetting` shows, then a chat sent to the computer. */
async function computer(ctx, line) {
  const { page, shot } = ctx;
  await computerSetting(ctx, line);
  await go(page, "/");
  await send(page, "Look at my notes");
  await page.waitForTimeout(800);
  await shot("sent");
}

/**
 * A cloud home's computer, deleted or new: the list, then its row in
 * Settings, whose `line` says so.
 */
async function computerSetting(ctx, line) {
  const { page, size, shot } = ctx;
  await drawer(ctx);
  if (size === "phone") await page.keyboard.press("Escape");
  await go(page, "/settings");
  await openHomeSetting(page, "Cloud");
  await page.getByText(line).scrollIntoViewIfNeeded();
  await shot("settings");
}

/** Opens a Credits disclosure if the page didn't open it itself. */
async function openCreditDetails(page, name) {
  const row = page.locator("details > summary").filter({ hasText: name });
  await row.waitFor();
  if (await row.evaluate((summary) => !summary.parentElement.open)) {
    await row.click();
  }
}

/** The payment methods and connected wallets, scrolled to their row. */
async function walletCard({ page, shot }) {
  await openCreditDetails(page, "Payment methods");
  await page.locator("section.methods").evaluate((e) => e.scrollIntoView());
  await shot("wallet");
}

/** Opens the wallet picker inside Payment methods. */
async function openWallets(page) {
  await openCreditDetails(page, "Payment methods");
  await page.getByRole("button", { name: "Add a payment method" }).click();
  await page.getByRole("radio", { name: /^Connect a wallet/ }).check();
}

/** The ways to connect a wallet, then Zeus's paste, empty. */
async function walletOptions(ctx) {
  await openWallets(ctx.page);
  await walletCard(ctx);
  await ctx.page.getByRole("button", { name: "Zeus", exact: true }).click();
  await ctx.page
    .getByRole("button", { name: "Connect", exact: true })
    .scrollIntoViewIfNeeded();
  await ctx.shot("paste");
}

/** Connects `wallet`, until the flow's panel says `line`. */
async function connectWallet({ page, shot }, wallet, line) {
  await openWallets(page);
  await page.getByRole("button", { name: wallet, exact: true }).click();
  const said = page.getByText(line);
  await said.waitFor({ timeout: 15_000 });
  await said.evaluate((e) => e.scrollIntoView({ block: "center" }));
  await shot("flow");
}

/**
 * Picks Coinos, whose page, served here, sends a tab without an opener back
 * to the return page. The app's tab takes the query and closes it; or,
 * unless `closes`, as where a browser won't, the return page says so.
 */
async function pageReturn({ page, shot }, { closes }) {
  const context = page.context();
  if (!closes) await context.addInitScript(() => (window.close = () => {}));
  await context.route("https://wallet.invalid/**", (route) => {
    const flow = new URL(route.request().url()).searchParams.get("flow");
    const query = `flow=${flow}&pubkey=ab&relay=wss://r.invalid`;
    const back = `${url}connect/nwc/return?${query}&fake=signed_in`;
    const body = `<script>if (!opener) location.replace("${back}")</script>`;
    return route.fulfill({ contentType: "text/html", body });
  });
  await openWallets(page);
  const popup = page.waitForEvent("popup");
  await page.getByRole("button", { name: "Coinos", exact: true }).click();
  const tab = await popup;
  if (closes) {
    await tab.waitForEvent("close", { timeout: 15_000 });
    const disconnect = page.getByRole("button", { name: "Disconnect" });
    await disconnect.waitFor({ timeout: 15_000 });
    await walletCard({ page, shot });
  } else {
    await tab
      .getByText("Your wallet is connecting")
      .waitFor({ timeout: 15_000 });
    await shot("handed-back", tab);
  }
}

/** Waits for `text`, then shoots the page there, as `step`. */
async function waitShot({ page, shot }, text, step) {
  const shown = page.getByText(text, { exact: typeof text === "string" });
  await shown.first().waitFor({ timeout: 15_000 });
  await shown.first().evaluate((e) => e.scrollIntoView({ block: "center" }));
  await shot(step);
}

/** Starts the plan from the wallet, until `text` shows. */
async function planFromWallet(ctx, text, step) {
  await ctx.page
    .getByRole("button", { name: "Start plan", exact: true })
    .click();
  await ctx.page
    .getByRole("button", { name: /^Pay .+ with / })
    .first()
    .click();
  await waitShot(ctx, text, step);
}

/** Asks for extra credits by a Lightning invoice. */
async function askInvoice({ page }) {
  await page
    .getByRole("button", { name: "Buy extra credits", exact: true })
    .click();
  await page.getByRole("radio", { name: /^Pay an invoice/ }).check();
  await page.getByRole("button", { name: "Show the invoice" }).click();
}

/** Connects Lexe's wallet, then opens the plan, which it may pay for. */
async function planAfterConnect({ page }) {
  await openWallets(page);
  await page.getByRole("button", { name: "Lexe", exact: true }).click();
  await page
    .getByRole("button", { name: "Disconnect" })
    .waitFor({ timeout: 15_000 });
  await openCreditDetails(page, "Manage plan");
  return page.getByRole("region", { name: "Plan", exact: true });
}

/** Selects the account number `shown`, which must copy as bare digits. */
async function selectNumber(shown) {
  const copied = await shown.evaluate((number) => {
    getSelection().selectAllChildren(number);
    return getSelection().toString();
  });
  if (!/^\d+$/.test(copied)) throw new Error(`Copied "${copied}"`);
}

/** Settings' button that opens account deletion. */
function deleteButton(page) {
  return page.getByRole("button", { name: "Delete account", exact: true });
}

/** Opens the account's deletion from Settings, as `step` if any. */
async function openDeletion({ page, shot }, step = "confirm") {
  await deleteButton(page).click();
  await page.getByRole("dialog").getByText("What is deleted").waitFor();
  if (step) await shot(step);
}

/**
 * Deletes the account with `password`, which leaves the field as it goes,
 * until `said` shows: no screen is saved while the field holds it.
 */
async function deleteWith(ctx, password, said) {
  await openDeletion(ctx, null);
  const dialog = ctx.page.getByRole("dialog");
  await dialog.getByLabel("Password", { exact: true }).fill(password);
  await dialog.getByRole("button", { name: "Delete account" }).click();
  await ctx.page.getByText(said).waitFor({ timeout: 15_000 });
  await ctx.shot("said");
}

/**
 * No scenario has neither plan nor credit: `plan_none`'s credit, once read,
 * spent in the page's copy of the views, through Vite's module of them.
 */
async function spendCredit(page) {
  await page.getByText("Credits", { exact: true }).waitFor();
  await page.evaluate(async () => {
    const { views } = await import("/src/lib/views.svelte.ts");
    views.credits = {
      ...views.credits,
      balance_micro: 0,
      balance: "0 credits",
      spendable: "0 credits",
    };
  });
}

/** Another tab, open on the account, as this one deletes it. */
async function deleteInOtherTab(ctx) {
  const other = await ctx.page.context().newPage();
  await other.goto(ctx.page.url());
  await other.getByText("lexe.bot is open in another tab").waitFor();
  await deleteWith(ctx, PASSWORD, "Your account was deleted.");
  await other.getByText("Your account was deleted.").waitFor();
  await ctx.shot("other-tab", other);
}

/** Opens Stripe's portal for the card and the renewal. */
async function portal({ page, shot }) {
  await openCreditDetails(page, "Payment methods");
  await page.getByRole("button", { name: "Manage on Stripe" }).click();
  await page.getByRole("link", { name: "Manage on Stripe" }).waitFor();
  await shot("portal");
}

/**
 * Searches the chats, in a phone's drawer: by the text of an answer, the
 * matches marked in its excerpt, then for words no chat holds.
 */
async function search({ page, size, shot }) {
  if (size === "phone") {
    await page.getByRole("button", { name: "Chats and homes" }).click();
  }
  const box = page.getByRole("searchbox", { name: "Search chats" });
  await box.fill("pasteis belem");
  await page.locator(".hit .excerpt").waitFor();
  await shot("text");
  await box.fill("lisbon");
  await page.locator(".hit", { hasNot: page.locator(".excerpt") }).waitFor();
  await shot("title");
  await box.fill("pasteis tokyo");
  await page.getByText("No chats match.").waitFor();
  await shot("none");
}

/** Starts the plan's checkout, until what `ends` it shows, as `step`. */
async function startPlan({ page, shot }, ends, step) {
  await page.getByRole("button", { name: "Start plan", exact: true }).click();
  await page
    .getByRole("button", { name: "Continue to Stripe", exact: true })
    .click();
  await page.getByRole("link", { name: "Continue on Stripe" }).waitFor();
  await shot("ready");
  await ends().waitFor({ timeout: 15_000 });
  await shot(step);
}

/** Pays for the plan, then for a top-up, each on Stripe's page. */
async function payThenTopUp(ctx) {
  const { page, shot } = ctx;
  const paid = (what) => page.getByText(what);
  await startPlan(ctx, () => paid(/^Paid\. The plan is paid until/), "paid");
  await page
    .getByRole("button", { name: "Buy extra credits", exact: true })
    .click();
  await page.getByText("25,000 credits", { exact: true }).waitFor();
  await shot("top-up");
  await page.getByRole("button", { name: "Continue to Stripe" }).click();
  await paid(/^Paid\. .* were added/).waitFor({ timeout: 15_000 });
  await shot("top-up-paid");
}

/** Removes the laptop from Settings, through the dialog's steps. */
async function removeHome({ page, shot }, { fails }) {
  await openHomeSetting(page, "Work laptop");
  await page.getByRole("button", { name: "Remove this home" }).click();
  const dialog = page.locator("dialog[open]");
  await shot("dialog");
  await dialog
    .getByLabel("Type the home's name to confirm")
    .fill("Work laptop");
  await shot("matched");
  await dialog.getByRole("button", { name: "Remove" }).click();
  await shot("removing");
  if (fails) {
    await dialog.getByRole("alert").waitFor();
    await shot("failed");
  } else {
    await dialog.waitFor({ state: "detached" });
    await shot("removed");
  }
}

/**
 * Sends a message, which stays pending while the server is out of sync, as
 * the chat's `status` says.
 */
async function sendUnsynced(ctx, status) {
  await send(ctx.page, "Look at my notes");
  await ctx.page.getByRole("main").getByText(status).waitFor();
  await ctx.shot("sent");
  await drawer(ctx);
}

/** Signs up with `email`, or without one if none. */
async function signUp(page, password, email) {
  if (email) await page.getByLabel("Email", { exact: true }).fill(email);
  else {
    await page
      .getByRole("button", { name: "Sign up without an email" })
      .click();
  }
  for (const field of await page.locator("input[type=password]").all()) {
    await field.fill(password);
  }
  const submit = email ? "Continue" : "Create account";
  await page.getByRole("button", { name: submit }).click();
}

/** Enters a mailed code on the code screen. */
async function enterCode(page, code) {
  await page.getByLabel("Code", { exact: true }).fill(code);
  await page.getByLabel("Code", { exact: true }).press("Enter");
}

/** Opens Settings' email dialog by its `button`. */
async function openEmail({ page, shot }, button, step) {
  await page.locator("#email").click();
  await page.getByRole("button", { name: button }).click();
  const dialog = page.locator("dialog");
  await dialog.waitFor();
  await shot(step);
  return dialog;
}

async function sendCode(dialog, email) {
  await dialog.getByLabel("Email", { exact: true }).fill(email);
  await dialog.getByRole("button", { name: "Send code" }).click();
}

async function confirmCode(dialog, code) {
  await dialog.getByLabel("Code", { exact: true }).fill(code);
  await dialog.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await dialog.getByRole("button", { name: /^(Add|Change) email$/ }).click();
}

/** Removes the email from its open dialog, with the password. */
async function removeEmail(page) {
  const dialog = page.locator("dialog");
  await dialog.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await dialog.getByRole("button", { name: "Remove email" }).click();
}

/**
 * A message the fake's agent keeps, its call, and the call's link to what
 * the home remembers in Settings.
 */
async function memory({ page, shot }) {
  await send(page, "Please remember I like tea");
  await page
    .getByRole("region", { name: "Messages" })
    .getByText("Noted in my memory")
    .waitFor();
  await shot("chat");
  await page.getByRole("button", { name: "1 step" }).click();
  await page.getByRole("link", { name: "What your agent remembers" }).click();
  await page.locator(".memory:focus").waitFor();
  await shot("settings");

  // An edit, which Save and Cancel follow, and the switch.
  const block = page.locator(".memory").first();
  await block.getByRole("button", { name: "Edit" }).first().click();
  const field = block.getByRole("textbox");
  await field.fill(`${await field.inputValue()}\nDrinks it green.`);
  await shot("edited");
  const memoryOn = page.getByRole("checkbox", { name: /Remember across/ });
  await memoryOn.scrollIntoViewIfNeeded();
  await shot("switch");
}

/**
 * A reply that cites its sources in footnotes, and one with a closing list
 * of them, each at its end.
 */
async function footnotes({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  // Each long URL must wrap within its reply, not widen it.
  const replied = async (text) => {
    await messages.getByText(text).waitFor();
    await messages.locator(".caret").waitFor({ state: "detached" });
    const wide = await messages
      .locator(".md")
      .evaluateAll((mds) => mds.some((md) => md.scrollWidth > md.clientWidth));
    if (wide) throw new Error(`A reply with "${text}" overflows its width`);
  };
  await send(page, "Is March a good time for Lisbon? Cite with footnotes.");
  await replied("one day in three");
  await shot("footnotes");
  await send(page, "What's on in Lisbon in March? List your sources.");
  await replied("Sources:");
  await shot("sources");
}

/**
 * A turn's steps folded: a dozen above the note of a turn stopped at its
 * bound with no reply, then a running turn's eleven above its newest.
 */
async function steps({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  await send(page, "Grind through my notes");
  await messages.getByText("Stopped after 12 steps.").waitFor();
  await shot("stopped");
  await go(page, "/");
  await send(page, "Toil through my notes");
  await messages.getByText("11 steps, 2 failed").waitFor();
  await shot("running");
}

/**
 * What a request cost, each in a new chat: a finished turn's on its steps,
 * closed and opened; a reply without steps; a reply under a credit; then a
 * turn still running.
 */
async function cost({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  await send(page, "Research Lisbon in March");
  const steps = messages.getByRole("button", {
    name: "2 steps",
    exact: true,
  });
  await steps.waitFor();
  await shot("finished");
  await steps.click();
  await messages
    .getByText("About 167 credits, including 2 web searches.", { exact: true })
    .waitFor();
  await shot("opened");
  await go(page, "/");
  await send(page, "Mull it over");
  await messages.getByRole("button", { name: "Reply cost" }).click();
  await messages.getByText("About 7 credits.", { exact: true }).waitFor();
  await shot("reply");
  await go(page, "/");
  await send(page, "A quick one");
  await messages.getByText("Here is a quick answer").waitFor();
  await messages.locator(".caret").waitFor({ state: "detached" });
  await shot("none");
  await go(page, "/");
  await send(page, "Toil through my notes");
  await messages.locator(".run", { hasText: /Working|Thinking/ }).waitFor();
  await shot("running");
}

/**
 * A reply with formulas inline and on lines of their own, one wider than a
 * phone, one in colour, drawn without it, one with a link, left as written,
 * and money beside them: its end, then its start.
 */
async function math({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  await send(page, "Show me some formulas.");
  await messages.getByText("shows as written").waitFor();
  await messages.locator(".caret").waitFor({ state: "detached" });
  await messages.locator(".math.drawn").first().waitFor();
  const reply = messages.locator(".md").last();
  const seen = await reply.evaluate((md) => ({
    drawn: md.querySelectorAll(".math.drawn").length,
    left: md.querySelectorAll(".math:not(.drawn)").length,
    wide: md.scrollWidth > md.clientWidth,
    widened: document.documentElement.scrollWidth > window.innerWidth,
  }));
  if (seen.drawn !== 11 || seen.left !== 1 || seen.wide || seen.widened) {
    throw new Error(
      `The formulas aren't as they should be: ${JSON.stringify(seen)}`,
    );
  }
  await shot("math-end");
  await reply.evaluate((md) => md.scrollIntoView({ block: "start" }));
  await shot("math-start");
}

/**
 * A chat's menu and its row's, each with Export, which saves the chat as a
 * Markdown file named for it. A phone's drawer holds the rows.
 */
async function exportChat({ page, size, shot }) {
  const title = "Three days in Lisbon";
  const drawer = () =>
    page.getByRole("button", { name: "Chats and homes" }).click();
  if (size === "phone") await drawer();
  await page.getByRole("link", { name: title }).click();
  await page.getByRole("main").getByText("Day 1").first().waitFor();
  await page.getByRole("button", { name: "Chat actions" }).click();
  await shot("chat-menu");
  await page.getByRole("menuitem", { name: "Export" }).click();
  const dialog = page.getByRole("dialog", { name: "Export chat" });
  await dialog.waitFor();
  await shot("parts");
  const saved = page.waitForEvent("download");
  await dialog.getByRole("button", { name: "Export" }).click();
  // WebKit on Linux writes each space as an underscore.
  const name = (await saved).suggestedFilename().replaceAll("_", " ");
  if (name !== `${title}.md`) throw new Error(`Saved as ${name}`);

  if (size === "phone") await drawer();
  await page.getByRole("button", { name: `More for ${title}` }).click();
  await shot("row-menu");
}

/**
 * The feedback form from a chat's menu: empty, then holding three
 * screenshots with the chat ticked, sending, and sent.
 */
async function feedback(ctx) {
  const dialog = await openFeedback(ctx);
  await ctx.shot("empty");
  await fillFeedback(dialog);
  await ctx.shot("filled");
  await dialog.getByRole("button", { name: "Send feedback" }).click();
  await ctx.shot("sending");
  await ctx.page.getByText("Sent. Thank you.").waitFor();
  await ctx.shot("sent");
}

/**
 * The feedback form failing to send, with the server out of reach. Escape,
 * pressed again and again while it sends, leaves it open.
 */
async function feedbackFails(ctx) {
  const dialog = await openFeedback(ctx);
  await fillFeedback(dialog);
  await dialog.getByRole("button", { name: "Send feedback" }).click();
  await dialog.getByRole("button", { name: "Sending" }).waitFor();
  for (let i = 0; i < 3; i++) await ctx.page.keyboard.press("Escape");
  await dialog.getByText("Couldn't send. Nothing was lost").waitFor();
  await ctx.shot("failed");
}

/** Opens a chat, then the feedback form from its menu. */
async function openFeedback({ page, size }) {
  const title = "Tidy Downloads";
  if (size === "phone") {
    await page.getByRole("button", { name: "Chats and homes" }).click();
  }
  await page.getByRole("link", { name: title }).click();
  await page.getByRole("main").getByText(title).first().waitFor();
  await page.getByRole("button", { name: "Chat actions" }).click();
  await page.getByRole("menuitem", { name: "Share feedback" }).click();
  const dialog = page.locator("dialog");
  await dialog.waitFor();
  return dialog;
}

/** Writes in the form, adds three plain screenshots and ticks the chat. */
async function fillFeedback(dialog) {
  await dialog
    .getByLabel("Your feedback")
    .fill("The reply stopped halfway through the list of files.");
  const shades = [
    [226, 232, 240],
    [203, 213, 225],
    [241, 245, 249],
  ];
  await dialog.locator("input[type=file]").setInputFiles(
    shades.map((shade, i) => ({
      name: `screenshot-${i + 1}.png`,
      mimeType: "image/png",
      buffer: plainPng(1280, 800, shade),
    })),
  );
  await dialog.getByRole("checkbox").check();
}

/** A PNG `width` by `height` pixels, all of colour `rgb`. */
function plainPng(width, height, rgb) {
  const chunk = (type, data) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body));
    return Buffer.concat([length, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  // 8 bits a channel, RGB.
  header.set([8, 2, 0, 0, 0], 8);
  // Each row: filter 0, then its pixels.
  const row = Buffer.concat([
    Buffer.from([0]),
    Buffer.from(Array.from({ length: width }, () => rgb).flat()),
  ]);
  const pixels = Buffer.concat(Array.from({ length: height }, () => row));
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(pixels)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** A question with a button per option, waiting, then answered by a tap. */
async function question({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  const options = messages.getByRole("group", { name: "Which size?" });
  await send(page, "Help me choose a shirt");
  await options.locator("button:enabled").first().waitFor();
  await shot("waiting");
  await options.getByRole("button", { name: "Medium" }).click();
  await messages.getByText("Medium it is.").waitFor();
  await shot("answered");
}

/** The fake's three made-up pictures of mugs, once each is drawn. */
async function pictures({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  await send(page, "Show me pictures of mugs");
  await messages.getByText("Here are three mugs.", { exact: false }).waitFor();
  const card = messages.getByRole("list", { name: "Pictures" });
  await page.waitForFunction(
    () => document.querySelectorAll(".pictures img").length === 3,
  );
  await card.scrollIntoViewIfNeeded();
  await shot("shown");
}

/** Waits until `count` of the images that `selector` finds are drawn. */
function drawnImages(page, selector, count) {
  return page.waitForFunction(
    ([selector, count]) =>
      [...document.querySelectorAll(selector)].filter(
        (img) => img.complete && img.naturalWidth > 0,
      ).length === count,
    [selector, count],
  );
}

/** The fake's four mugs, once the three with pictures are drawn. */
async function products({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  await send(page, "Show me some products");
  await messages
    .getByText("I would take the blue one", { exact: false })
    .waitFor();
  const card = messages.getByRole("list", { name: "Products" });
  await page.waitForFunction(
    () => document.querySelectorAll(".products img").length === 3,
  );
  // The row is taller than a screen, so it shows from its top once the
  // reply ends.
  await page.getByRole("button", { name: "Send" }).waitFor();
  await card.evaluate((row) => row.scrollIntoView({ block: "start" }));
  await shot("shown");
}

/** The fake's six tennis courts, once their pictures are drawn, then a bare
 * place, a name alone. */
async function places({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  await send(page, "Find places to play tennis");
  await page.waitForFunction(
    () => document.querySelectorAll(".places img").length === 6,
  );
  await page.getByRole("button", { name: "Send" }).waitFor();
  const card = messages.getByRole("list", { name: "Places" });
  await card.evaluate((row) => row.scrollIntoView({ block: "start" }));
  await shot("full");
  await send(page, "Bare places, please");
  const bare = messages.getByRole("list", { name: "Places" }).nth(1);
  await bare.waitFor();
  await page.getByRole("button", { name: "Send" }).waitFor();
  await bare.scrollIntoViewIfNeeded();
  await shot("bare");
}

/** The fake's order, out for delivery, then delayed. */
async function order({ page, shot }) {
  const messages = page.getByRole("region", { name: "Messages" });
  await send(page, "Where is my order?");
  const card = messages.getByRole("region", { name: /^Order from/ }).last();
  await card.waitFor();
  await card.scrollIntoViewIfNeeded();
  await shot("out-for-delivery");
  await send(page, "Is my order delayed?");
  await messages.getByText("Delayed", { exact: true }).waitFor();
  await card.scrollIntoViewIfNeeded();
  await shot("delayed");
}

/**
 * The agent's hand-over of its browser, then the live view of the tab:
 * watching, in control, and paused once nothing happened for 3 minutes,
 * which the page's clock skips.
 */
async function liveView({ page, size, shot }) {
  await page.clock.install();
  if (size === "phone") {
    await page.getByRole("button", { name: "Chats and homes" }).click();
  }
  await page.getByRole("link", { name: "A mug from the shop" }).click();
  const card = page.locator(".block.hand_over");
  await card.waitFor();
  await card.scrollIntoViewIfNeeded();
  await shot("card");
  // Its tab is open, so the chat's header opens its view.
  await page
    .locator(".chat-head")
    .getByRole("button", { name: "See the agent's browser" })
    .click();
  const view = page.getByRole("dialog", { name: "Your agent's browser" });
  await view.getByRole("img").waitFor();
  await shot("watching");
  await view.getByRole("button", { name: "Take control" }).click();
  await view.getByText("You have control").waitFor();
  await shot("control");
  await page.clock.fastForward("03:10");
  await view.getByRole("button", { name: "Resume" }).waitFor();
  await shot("paused");
}

/**
 * A chat on Cloud with its closed lock, its sheet and its picker; then the
 * chat on the laptop, whose row in the list has the open lock, and its sheet.
 */
async function levels({ page, size, shot }) {
  const list = async () => {
    if (size !== "phone") return;
    await page.getByRole("button", { name: "Chats and homes" }).click();
    await page.waitForTimeout(400);
  };
  const lock = page.getByRole("button", { name: /^Who can read this chat/ });
  const dialog = page.getByRole("dialog");
  const close = dialog.getByRole("button", { name: "Close" });
  await list();
  await page.getByRole("link", { name: "Three days in Lisbon" }).click();
  await lock.waitFor();
  if (size === "phone") await tapsAt44(lock);
  await shot("tee");
  await lock.click();
  await dialog.getByText("Only you.").waitFor();
  if (size === "phone") await tapsAt44(close);
  await shot("tee-sheet");
  await close.click();
  await page.getByRole("button", { name: /^Model:/ }).click();
  await page.getByRole("menu").waitFor();
  await shot("picker");
  await page.keyboard.press("Escape");
  await list();
  if (size === "phone") await shot("list");
  await page.getByRole("link", { name: /^Weekly report/ }).click();
  await lock.waitFor();
  await shot("unchecked");
  await lock.click();
  await dialog.getByText("You, and whoever runs the model.").waitFor();
  await shot("unchecked-sheet");
}

/**
 * Throws unless a tap 21 px from `target`'s centre, each way, lands on it,
 * as it does on a tap target 44 px across.
 */
async function tapsAt44(target) {
  const box = await target.boundingBox();
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  for (const [dx, dy] of [
    [-21, 0],
    [21, 0],
    [0, -21],
    [0, 21],
  ]) {
    const hit = await target.evaluate(
      (e, [px, py]) => e.contains(document.elementFromPoint(px, py)),
      [x + dx, y + dy],
    );
    if (!hit) throw new Error(`A tap ${dx}, ${dy} from its centre missed`);
  }
}

async function send(page, text) {
  await page.locator("#composer-text").fill(text);
  await page.getByRole("button", { name: "Send" }).click();
}

async function drawer({ page, size, shot }) {
  if (size !== "phone") return;
  await page.getByRole("button", { name: "Chats and homes" }).click();
  await page.waitForTimeout(400);
  await shot("drawer");
}

/** Starts a new chat from the sidebar, which is in the drawer on a phone. */
async function newChat({ page, size }) {
  if (size === "phone") {
    await page.getByRole("button", { name: "Chats and homes" }).click();
  }
  await page.getByRole("link", { name: "New chat" }).click();
}

/**
 * On the free tier, a turn that thinks on while turns in two other chats
 * spend the day's credits: then the limit stands in its chat's box, beside
 * Stop.
 */
async function freeStop(ctx) {
  const { page, size, shot } = ctx;
  await send(page, "Toil on");
  await page.getByRole("button", { name: "Stop" }).waitFor();
  for (const text of ["A quick one", "Another quick one"]) {
    await newChat(ctx);
    await send(page, text);
    await page
      .getByRole("region", { name: "Messages" })
      .getByText("Sure! Here is a quick answer")
      .waitFor();
  }
  if (size === "phone") {
    await page.getByRole("button", { name: "Chats and homes" }).click();
  }
  await page.getByRole("link", { name: /Toil on/ }).click();
  await page
    .locator(".foot.out")
    .getByRole("button", { name: "Stop" })
    .waitFor();
  await page.waitForTimeout(400);
  await shot("stop");
}

/** On the free tier: the phone's drawer, then a chat of the day before. */
async function freeChat(ctx) {
  const { page, shot } = ctx;
  await drawer(ctx);
  await page.getByRole("link", { name: /Three days in Lisbon/ }).click();
  await page
    .getByRole("main")
    .getByText(/Lisbon in March/)
    .first()
    .waitFor();
  await page.waitForTimeout(400);
  await shot("chat");
}

/** Opens the new chat's menu of models. */
async function modelMenu({ page, shot }) {
  await page.getByRole("button", { name: /^Model: / }).click();
  await page.getByRole("menu").waitFor();
  await page.waitForTimeout(200);
  await shot("menu");
}

/** Opens the chat waiting at an offer, until its card shows `text`. */
async function offerCard(ctx, text) {
  const { page, shot } = ctx;
  await drawer(ctx);
  await page.getByRole("link", { name: /Acme's invoice/ }).click();
  await page.getByText(text).waitFor();
  await page.waitForTimeout(400);
  await shot("card");
}

/**
 * The cloud home's connectors in Settings: the list, the step that adds a
 * server by its address, refused there and then failed at the server, and
 * TickTick's step by a pasted token.
 */
async function connectors({ page, shot }) {
  await page.locator("#connect_service").click();
  const name = "Add a service by its address";
  const add = page.getByRole("button", { name }).first();
  await add.scrollIntoViewIfNeeded();
  await shot("list");

  await add.click();
  const address = page.getByLabel("Address", { exact: true });
  await address.scrollIntoViewIfNeeded();
  await shot("address");
  await address.fill("https://me:secret@tasks.example.com/mcp");
  const agree = page.getByRole("button", { name: "Agree and continue" });
  await agree.click();
  await page.getByText("Take the sign-in out of the address").waitFor();
  await shot("refused");
  await address.fill("https://tasks.invalid/mcp");
  await agree.click();
  const failed = page.getByText("Couldn't connect tasks.invalid.");
  await failed.waitFor();
  await failed.scrollIntoViewIfNeeded();
  await shot("failed");

  await page.getByRole("link", { name: "Settings", exact: true }).click();
  await page.getByRole("link", { name: /^TickTick/ }).click();
  await page.getByRole("button", { name: "Sign in to TickTick again" }).click();
  await page.getByRole("button", { name: "Use an API token instead" }).click();
  await page.getByLabel("API token").scrollIntoViewIfNeeded();
  await shot("token");
}

/**
 * HEY's tool that sends, which asks every time, then its tool that adds a
 * to-do, allowed always, as Settings then says.
 */
async function connectorAllowed(ctx) {
  const { page, size, shot } = ctx;
  const messages = page.getByRole("region", { name: "Messages" });
  await drawer(ctx);
  await page.getByRole("link", { name: "Thanking Hatch" }).click();
  const allow = page.getByRole("button", { name: "Allow", exact: true });
  await allow.waitFor();
  await page.waitForTimeout(400);
  await shot("send");
  await allow.click();
  await messages.getByText("Sent. Hatch has your thanks.").waitFor();

  await send(page, "Add a to-do to pay Hatch's invoice");
  const always = page.getByRole("button", { name: "Always allow" });
  await always.waitFor();
  await page.waitForTimeout(400);
  await shot("todo");
  await always.click();
  await messages.getByText("It's on your to-dos at HEY").waitFor();

  if (size === "phone") {
    await page.getByRole("button", { name: "Chats and homes" }).click();
  }
  await page.getByRole("button", { name: "Account" }).click();
  await page.getByRole("menuitem", { name: "Settings" }).click();
  await page.getByRole("link", { name: /^HEY/ }).click();
  const allowed = page.getByText("Always allowed");
  await allowed.scrollIntoViewIfNeeded();
  await shot("settings");
}

/** Signs out from the account's menu, through its steps. */
async function signOut({ page, shot }) {
  await page.getByRole("button", { name: "Account" }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await shot("sign-out");
  await page
    .locator("dialog")
    .getByRole("button", { name: "Sign out" })
    .click();
  // The fake clears this device for 400 ms.
  await page.getByText("Signing out").waitFor();
  await shot("signing-out");
  // The person still has the account, so the sign-in page shows.
  await page.getByRole("heading", { name: "Sign in" }).waitFor();
  await shot("signed-out");
}

/** What has focus, and whether the page is wider than its window. */
function describePage() {
  const active = document.activeElement;
  const name = active?.getAttribute("aria-label") ?? active?.textContent ?? "";
  const focus =
    !active || active === document.body
      ? "body"
      : `${active.tagName.toLowerCase()} "${name.trim().slice(0, 40)}"`;
  const sideways = document.documentElement.scrollWidth > innerWidth;
  return `focus ${focus}${sideways ? ", SCROLLS SIDEWAYS" : ""}`;
}

/** Capture the shape and words of the credit summary with the fake client. */
async function creditsSimple(out) {
  const layouts = [
    { width: 390, height: 844 },
    { width: 1190, height: 796 },
    { width: 1440, height: 900 },
    { width: 1735, height: 1000 },
  ];
  const scenes = [
    { name: "chat", fake: "free_day_left", text: "62 credits left" },
    { name: "low", fake: "free_day_low", text: "Only 8 credits left" },
    {
      name: "out",
      fake: "free_day_spent",
      text: "Out of credits. More at 4:00 PM.",
    },
    { name: "paid-chat", fake: "signed_in", text: "15,345 credits left" },
    {
      name: "credits",
      fake: "free_day_left",
      text: "62 credits left",
      credits: true,
    },
    {
      name: "paid",
      fake: "signed_in",
      text: "15,345 credits left",
      credits: true,
    },
    {
      name: "failed",
      fake: "plan_due_card",
      text: "Your $25 payment failed.",
      credits: true,
      phone: true,
    },
    {
      name: "ending",
      fake: "plan_renewal_off",
      text: "Ends on Jan 20, 2027.",
      credits: true,
      phone: true,
    },
    {
      name: "reply",
      fake: "signed_in",
      text: "About 167 credits, including 2 web searches.",
      phone: true,
    },
  ];
  await mkdir(out, { recursive: true });
  const server = await createServer({
    logLevel: "warn",
    server: { host: "127.0.0.1", port: 5367, strictPort: true },
  });
  let browser;
  const report = [];
  try {
    if (!server.config.env.DEV || process.env.VITE_LEXE_BOT_CLIENT !== "fake") {
      throw new Error("Credits captures need fake Vite dev");
    }
    await server.listen();
    const url = server.resolvedUrls.local[0];
    const origin = new URL(url).origin;
    browser = await chromium.launch();
    for (const viewport of [...layouts, { width: 320, height: 844 }]) {
      const probe = viewport.width === 320;
      const phone = viewport.width <= 390;
      for (const colorScheme of viewport.width === 390 ? THEMES : ["light"]) {
        for (const scene of scenes) {
          if (scene.phone && (!phone || colorScheme !== "light")) continue;
          const context = await browser.newContext({
            viewport,
            colorScheme,
            locale: "en-US",
            timezoneId: "America/Los_Angeles",
            reducedMotion: "reduce",
            isMobile: phone,
            hasTouch: phone,
          });
          try {
            await context.route("**/*", (route) =>
              new URL(route.request().url()).origin === origin
                ? route.continue()
                : route.abort(),
            );
            const page = await context.newPage();
            page.setDefaultTimeout(15_000);
            const errors = [];
            page.on("pageerror", (e) => errors.push(e.message));
            await page.clock.setFixedTime(new Date("2026-12-31T20:00:00Z"));
            await page.goto(
              `${url}${scene.credits ? "credits" : ""}?fake=${scene.fake}`,
            );
            const main = page.getByRole("main");
            if (scene.credits) {
              await main
                .getByRole("heading", { name: "Credits", exact: true })
                .waitFor();
            } else if (scene.name === "reply") {
              await send(page, "Research Lisbon in March");
              await main
                .getByText("Lisbon is mild in March", { exact: false })
                .waitFor();
              await main
                .getByRole("button", { name: "2 steps", exact: true })
                .click();
            } else {
              if (phone)
                await page
                  .getByRole("button", { name: "Chats and homes" })
                  .click();
              await page
                .getByRole("link", { name: "Three days in Lisbon" })
                .click();
              if (phone)
                await page
                  .getByRole("link", { name: "Three days in Lisbon" })
                  .waitFor({ state: "hidden" });
              await main.locator(".reply").last().waitFor();
            }

            const text = main.getByText(scene.text, { exact: true });
            await text.waitFor();
            await page.evaluate(() => document.fonts.ready);
            const overflow = await main.evaluate((e) =>
              [e, ...e.querySelectorAll(".credits, .foot, .credit-limit")].some(
                (part) => part.scrollWidth > part.clientWidth + 1,
              ),
            );
            const detail = await page.evaluate(describePage);
            const file = `built-${scene.name}-${viewport.width}-${colorScheme}.png`;
            if (
              overflow ||
              errors.length ||
              detail.includes("SCROLLS SIDEWAYS")
            ) {
              throw new Error(
                `${file}: ${detail}; ${overflow ? "main content overflows; " : ""}${errors.join(", ")}`,
              );
            }
            if (!probe) {
              await page.screenshot({
                path: `${out}/${file}`,
                animations: "disabled",
              });
              // biome-ignore lint/performance/useDomNodeTextContent: Record only what the screenshot shows.
              report.push(`${file}\n${await main.innerText()}`);
              console.log(file);
            }

            if (viewport.width === 390 && colorScheme === "light") {
              if (scene.name === "credits") {
                const button = main.getByRole("button", {
                  name: "Start plan",
                  exact: true,
                });
                await button.focus();
                await page.keyboard.press("Tab");
                await main
                  .locator("summary:focus-visible")
                  .filter({ hasText: "Plan details" })
                  .waitFor();
                await page.keyboard.press("Enter");
                await main.locator("details[open] .plan").waitFor();
                await button.click();
                await main
                  .getByText("How do you want to pay?", { exact: true })
                  .waitFor();
              }
              if (scene.name === "paid") {
                await main
                  .getByRole("button", {
                    name: "Buy extra credits",
                    exact: true,
                  })
                  .click();
                await main.locator(".extra input:focus").waitFor();
              }
              if (scene.name === "out") {
                await main
                  .getByRole("link", { name: "See plan", exact: true })
                  .click();
                await main
                  .getByRole("button", { name: "Start plan", exact: true })
                  .waitFor();
              }
            }
          } finally {
            await context.close();
          }
        }
      }
    }
    await writeFile(`${out}/built-words.txt`, `${report.join("\n\n")}\n`);
    console.log("Checked all nine screens at 320 pixels");
  } finally {
    await browser?.close();
    await server.close();
  }
}

/** Capture the Settings overview and the places it opens on a pictured fake. */
async function settingsOverview(out) {
  const layouts = [
    { width: 1735, height: 1000 },
    { width: 1440, height: 900 },
    { width: 1190, height: 796 },
    { width: 390, height: 844 },
  ];
  const server = await createServer({
    logLevel: "warn",
    server: { host: "127.0.0.1", port: 5368, strictPort: true },
    plugins: [
      {
        name: "settings-picture-mac-offer",
        enforce: "pre",
        // The reference pictures include the Mac download. Simulate the
        // production gate for these dev-server captures of a fake account.
        transform(code, id) {
          if (!/\/(?:settings\/overview\.ts|ui\/MacApp\.svelte)$/.test(id))
            return;
          const patched = code.replace('clientKind === "prod"', "true");
          if (patched === code)
            throw new Error(`Mac download gate not found in ${id}`);
          return patched;
        },
      },
    ],
  });
  const report = [];
  let browser;
  try {
    if (!server.config.env.DEV || process.env.VITE_LEXE_BOT_CLIENT !== "fake") {
      throw new Error("Settings captures need fake Vite dev");
    }
    await mkdir(out, { recursive: true });
    await server.listen();
    const origin = new URL(server.resolvedUrls.local[0]).origin;
    browser = await chromium.launch();
    for (const viewport of layouts) {
      for (const colorScheme of THEMES) {
        const phone = viewport.width === 390;
        const context = await browser.newContext({
          viewport,
          colorScheme,
          locale: "en-US",
          timezoneId: "America/Los_Angeles",
          reducedMotion: "reduce",
          isMobile: phone,
          hasTouch: phone,
        });
        try {
          await context.route("**/*", (route) =>
            new URL(route.request().url()).origin === origin
              ? route.continue()
              : route.abort(),
          );
          const page = await context.newPage();
          page.setDefaultTimeout(20_000);
          const errors = [];
          page.on("pageerror", (e) => errors.push(e.name));
          await page.clock.setFixedTime(new Date("2026-12-31T20:00:00Z"));
          await page.goto(`${origin}/settings?fake=signed_in`);
          const overview = page.locator(".overview").filter({
            has: page.getByRole("heading", { name: "Settings", exact: true }),
          });
          const main = page.getByRole("main");
          await overview.waitFor();
          await page.evaluate(async () => {
            const { picturedSettings } = await import("/src/test/settings.ts");
            const { views } = await import("/src/lib/views.svelte.ts");
            // The live fake holds the browser lease. Give each fixture fake
            // its own lease, as in the unit tests.
            Object.defineProperty(navigator, "locks", {
              value: undefined,
              configurable: true,
            });
            try {
              const fixture = await picturedSettings();
              views.session = { kind: "ready", account: fixture.account };
              views.homes = fixture.homes;
              views.settings = fixture.settings;
              views.bots = fixture.bots ?? null;
            } finally {
              Reflect.deleteProperty(navigator, "locks");
            }
          });
          await overview.getByText("Get lexe.bot for Mac").waitFor();
          const shot = async (name) => {
            await page.evaluate(() => document.fonts.ready);
            const issues = await main.evaluate((element) => {
              const horizontal = [
                element,
                ...element.querySelectorAll(
                  ".overview, .detail, .sheet, .card",
                ),
              ].some((part) => part.scrollWidth > part.clientWidth + 1);
              return { horizontal, secret: /#k=/.test(element.textContent) };
            });
            if (errors.length || issues.horizontal || issues.secret) {
              throw new Error(
                `${name} capture failed its page checks: ${JSON.stringify({ ...issues, errors })}`,
              );
            }
            await page.screenshot({
              path: `${out}/${name}.png`,
              animations: "disabled",
            });
            report.push(name);
          };
          const prefix = `settings-${viewport.width}x${viewport.height}-${colorScheme}`;
          await shot(prefix);
          const height = await overview.evaluate(
            (e) => e.scrollHeight - e.clientHeight,
          );
          if (phone) {
            await overview.evaluate(
              (element) =>
                (element.scrollTop =
                  (element.scrollHeight - element.clientHeight) / 2),
            );
            await shot(`${prefix}-middle`);
          }
          if (height > 0) {
            await overview.evaluate(
              (element) => (element.scrollTop = element.scrollHeight),
            );
            await shot(`${prefix}-bottom`);
          }
          if (!phone && colorScheme === "light" && viewport.width === 1440) {
            await overview.getByRole("link", { name: "Back to chats" }).click();
            await page.getByRole("button", { name: "Account" }).click();
            await page.locator(".account .settings-dot").waitFor();
            await page.locator("[role=menuitem] .settings-dot").waitFor();
            await shot("chat-settings-dot");
            continue;
          }
          if (!phone || colorScheme !== "light") continue;

          // Check real keyboard progression through the overview and both
          // return paths, as well as the row heights on the phone.
          await overview.getByRole("link", { name: "Back to chats" }).focus();
          const tabOrder = await overview
            .locator(".warning, .setting, .version")
            .evaluateAll((rows) =>
              rows.map((row) => [row.id, row.getBoundingClientRect().height]),
            );
          if (tabOrder.length !== 32)
            throw new Error(`Unexpected tab order length ${tabOrder.length}`);
          for (const [id, height] of tabOrder) {
            if (height < 44)
              throw new Error(`A Settings row is under 44px: ${id}`);
            await page.keyboard.press("Tab");
            await page.waitForFunction(
              (id) => document.activeElement?.id === id,
              id,
            );
          }
          const places = await overview
            .locator("a.setting")
            .evaluateAll((links) => links.map((link) => link.id));
          let home = 0;
          for (const id of places) {
            const row = overview
              .locator("[id]")
              .filter({ visible: true })
              .and(page.locator(`[id=${JSON.stringify(id)}]`));
            await row.click();
            await main
              .getByRole("link", { name: "Settings", exact: true })
              .waitFor();
            const file = id.startsWith("home/")
              ? ["cloud-home", "laptop-home"][home++]
              : id.split("/")[0].replaceAll("_", "-");
            await shot(file);
            if (id === "privacy") {
              const picker = page.getByRole("button", {
                name: /^When TEE models only is off:/,
              });
              await picker.click();
              const menu = page.getByRole("menu", {
                name: "When TEE models only is off",
              });
              await menu.waitFor();
              const [trigger, items] = await Promise.all([
                picker.boundingBox(),
                menu.boundingBox(),
              ]);
              if (!trigger || !items || items.y < trigger.y + trigger.height) {
                throw new Error("The privacy menu overlaps its picker");
              }
              await shot("privacy-menu");
              await page.keyboard.press("Escape");
            }
            if (id === "connect_service") {
              const connect = page.locator(".detail");
              const options = [
                ["Google", "connect-google"],
                ["HEY", "connect-hey"],
                ["Add a service by its address", "connect-by-address"],
              ];
              for (const [name, file] of options) {
                await connect.getByRole("button", { name }).click();
                await shot(file);
                await connect.getByRole("button", { name: "Cancel" }).click();
              }
              const homes = await page.evaluate(async () => {
                const { views } = await import("/src/lib/views.svelte.ts");
                const homes = views.homes;
                // This picture shows a new connection, before TickTick was added.
                views.homes = homes.map((home) => ({
                  ...home,
                  connectors: home.connectors.filter(
                    ({ name }) => name !== "TickTick",
                  ),
                }));
                return homes;
              });
              await connect.getByRole("button", { name: /TickTick/ }).click();
              await shot("connect-ticktick");
              await page.evaluate(async (homes) => {
                const { views } = await import("/src/lib/views.svelte.ts");
                views.homes = homes;
              }, homes);
            }
            await main
              .getByRole("link", { name: "Settings", exact: true })
              .click();
            await page.waitForFunction(
              (id) => document.activeElement?.id === id,
              id,
            );
          }

          await overview.locator("#name").click();
          await main
            .getByRole("heading", { name: "Name", exact: true })
            .waitFor();
          await page.goBack();
          await page.waitForFunction(
            () => document.activeElement?.id === "name",
          );
          for (const [id, file] of [
            ["sign_out", "sign-out"],
            ["delete_account", "delete-account"],
          ]) {
            await overview.locator(`#${id}`).click();
            await page.getByRole("dialog").waitFor();
            await shot(file);
            await page
              .getByRole("dialog")
              .getByRole("button", { name: "Cancel" })
              .click();
          }
        } finally {
          await context.close();
        }
      }
    }
    await writeFile(`${out}/report.txt`, `${report.join("\n")}\n`);
    console.log(
      `Captured ${report.length} Settings images and checked phone tab order, return focus and row heights`,
    );
  } finally {
    await browser?.close();
    await server.close();
  }
}

const [out, ...names] = process.argv.slice(2);
if (!out) throw new Error("Usage: node scripts/shots.mjs <out> [name...]");
if (names.length === 1 && names[0] === "credits-simple") {
  await creditsSimple(out);
  process.exit(0);
}
if (names.length === 1 && names[0] === "settings-overview") {
  await settingsOverview(out);
  process.exit(0);
}
await rm(out, { recursive: true, force: true });

const asked = ({ name }) => !names.length || names.includes(name);
/** First capture the scenarios, then the additional pages. */
const SHOTS = [
  ...Object.entries(SCENARIOS).map(([name, show]) => ({
    name,
    scenario: name,
    path: "/",
    show,
  })),
  ...Object.entries(PAGES).map(([name, page]) => ({ name, ...page })),
].filter(asked);
const SMALL_SHOTS = Object.entries(SMALL)
  .map(([name, page]) => ({ name, ...page }))
  .filter(asked);

const server = await createServer({ logLevel: "warn" });
await server.listen();
const url = server.resolvedUrls.local[0];
const report = [];
let failures = 0;

/** Capture a scenario or page in a fresh browser context and write it to `dir`. */
async function shoot({ browser, dir, size, options, theme, shown }) {
  const { name, scenario, path, show, splash } = shown;
  const context = await browser.newContext({
    ...options,
    colorScheme: theme,
    reducedMotion: "reduce",
  });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  let n = 0;
  const shot = async (step, tab = page) => {
    // Give styles and fonts time to settle before taking the screenshot.
    await tab.waitForTimeout(100);
    await tab.evaluate(() => document.fonts.ready);
    const file = `${dir}/${name}-${++n}-${step}.png`;
    await tab.screenshot({ path: file });
    report.push(`${file}: ${await tab.evaluate(describePage)}`);
  };
  try {
    // The query goes before a mailed link's fragment.
    const [route, fragment] = path.split("#");
    const join = route.includes("?") ? "&" : "?";
    const hash = fragment === undefined ? "" : `#${fragment}`;
    await page.goto(`${url}${route.slice(1)}${join}fake=${scenario}${hash}`);
    if (splash) {
      await page.locator(".splash").getByText(splash).waitFor();
      await shot("splash");
    }
    await page.locator(".splash").waitFor({ state: "detached" });
    await page.waitForTimeout(500);
    await shot("start");
    await show({ page, size, shot });
  } catch (e) {
    failures++;
    report.push(`${dir}/${name}: FAILED ${e.message}`);
  }
  for (const error of errors) {
    report.push(`${dir}/${name}: exception ${error}`);
  }
  await context.close();
}

try {
  for (const [name, type] of Object.entries(BROWSERS)) {
    const browser = await type.launch();
    for (const [size, options] of Object.entries(SIZES)) {
      for (const theme of THEMES) {
        const dir = `${out}/${name}/${size}-${theme}`;
        await mkdir(dir, { recursive: true });
        for (const shown of SHOTS) {
          await shoot({ browser, dir, size, options, theme, shown });
        }
      }
    }
    for (const [window, options] of Object.entries(SMALL_SIZES)) {
      const dir = `${out}/${name}/${window}-light`;
      await mkdir(dir, { recursive: true });
      for (const shown of SMALL_SHOTS) {
        if (shown.sizes && !shown.sizes.includes(window)) continue;
        const layout = { size: "phone", theme: "light", options };
        await shoot({ browser, dir, ...layout, shown });
      }
    }
    await browser.close();
  }
} finally {
  await server.close();
}

await writeFile(`${out}/report.txt`, `${report.join("\n")}\n`);
console.log(report.join("\n"));
if (failures) process.exit(1);
