/**
 * The deployment serving the app. Outside prod, a banner names it on every
 * page but the landing page.
 */

import * as api from "./api";

export const site = $state<{
  /** `null` until loaded, or if it couldn't be. */
  deployEnv: api.DeployEnv | null;
  /**
   * Whether anyone may sign up. Until loaded, or if it couldn't be, as if
   * so: the server still refuses a key it doesn't admit.
   */
  signupOpen: boolean;
  /** Whether the server takes an email address; likewise. */
  takesEmail: boolean;
}>({ deployEnv: null, signupOpen: true, takesEmail: true });

/** Loads the site. If it can't, the app goes on without a banner. */
export async function loadSite(): Promise<void> {
  try {
    const loaded = await api.getSite();
    site.deployEnv = loaded.deploy_env;
    site.signupOpen = loaded.signup_open;
    site.takesEmail = loaded.takes_email;
  } catch {
    // Left unknown.
  }
  if (site.deployEnv === "staging") showStagingIcons();
}

/**
 * The logo kit's staging icons, in `public/`, for the production ones
 * `index.html` names. One build serves every environment, so the server
 * sends the same files everywhere and the app swaps them at run time.
 */
const STAGING_ICONS: Record<string, string> = {
  "/favicon.ico": "/favicon-staging.ico",
  "/favicon.svg": "/favicon-staging.svg",
};

/** Shows the staging icons in the browser's tab. */
function showStagingIcons(): void {
  const links = document.querySelectorAll<HTMLLinkElement>('link[rel="icon"]');
  for (const link of links) {
    const staging = STAGING_ICONS[link.getAttribute("href") ?? ""];
    if (staging) link.href = staging;
  }
}

/** What the banner says in each environment. */
const BANNERS: Record<api.DeployEnv, string | null> = {
  dev: "Dev. The fleet and the money are fake.",
  staging:
    "Staging. Money here is fake, and accounts and desktops may be deleted without notice.",
  prod: null,
};

/**
 * The banner at `path`, if any. Never on the landing page, which is
 * prerendered the same for every environment.
 */
export function bannerText(
  deployEnv: api.DeployEnv | null,
  path: string,
): string | null {
  if (!deployEnv || path === "/") return null;
  return BANNERS[deployEnv];
}
