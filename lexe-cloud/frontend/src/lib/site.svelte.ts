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
