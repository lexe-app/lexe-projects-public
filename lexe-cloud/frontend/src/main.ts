import "@fontsource-variable/inter/opsz.css";
import "@fontsource-variable/jetbrains-mono";
import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import { checkBuild } from "./lib/build.svelte";
import { takeStripeReturn } from "./lib/credits/stripe";
import { takeInviteLink } from "./lib/invite";
import { loadSite } from "./lib/site.svelte";

const root = document.getElementById("root")!;

// The banner shows once this resolves; the app doesn't wait for it.
void loadSite();

// A tab left in the background may be older than the site when it returns.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") void checkBuild();
});

// Back from Stripe's page, the app opens on the page the top-up was started
// on, whose card resumes it.
takeStripeReturn();

// An invite link's code leaves the address bar before anything renders.
takeInviteLink();

// A prerendered page gives way to the app, which renders the same page in
// the same task, so nothing flashes.
root.replaceChildren();
mount(App, { target: root });
