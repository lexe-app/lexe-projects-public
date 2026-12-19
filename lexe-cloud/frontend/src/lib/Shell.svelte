<script lang="ts">
import type { Snippet } from "svelte";
import { build } from "./build.svelte";
import Link from "./Link.svelte";
import { router } from "./router.svelte";
import { session, signedIn } from "./session.svelte";
import { bannerText, site } from "./site.svelte";

/**
 * The site's banners, header, `<main>` and footer around a page. The app
 * and the prerendered landing page share it, so they lay out the same; the
 * landing page, the same in every build, never says it is outdated.
 */
let { children }: { children: Snippet } = $props();

const current = (href: string) =>
  router.path === href ? ("page" as const) : undefined;

const banner = $derived(bannerText(site.deployEnv, router.path));

/** The header's and footer's logo: the logo kit's lockup, from `public/`. */
const LOCKUP = "/lockup.svg";

/** The kit's tag under the header's lockup on staging, from `public/`. */
const STAGING_TAG = "/staging-tag.svg";
</script>

<a class="skip-link" href="#main">Skip to content</a>

{#if banner}
  <div class="site-banner" role="note">
    <div class="wrap">{banner}</div>
  </div>
{/if}
{#if build.outdated && router.path !== "/"}
  <div class="site-banner update-bar" role="alert">
    <div class="wrap">
      This page has been updated. Reload to keep using it.
      <button type="button" class="small" onclick={() => location.reload()}
        >Reload</button
      >
    </div>
  </div>
{/if}

<header class="site-header">
  <div class="wrap">
    <Link href="/" class="home" aria-label="lexe.cloud home">
      {#if site.deployEnv === "staging"}
        <!-- The lockup and its tag drawn as one, so they scale together, in
             lockup.svg's units, which are staging-tag.svg's too. The tag
             hangs below the lockup's box, from the l's foot (x 73), a bar's
             height (8) under the baseline (y 33.25), as in the kit's
             preview. -->
        <svg
          class="logo"
          width="279.07"
          height="36.5"
          viewBox="0 0 279.07 36.5"
          preserveAspectRatio="xMinYMid meet"
          role="img"
          aria-label="lexe.cloud staging"
        >
          <image href={LOCKUP} width="279.07" height="36.5" />
          <image
            href={STAGING_TAG}
            x="73"
            y="41.25"
            width="92.31"
            height="12.34"
          />
        </svg>
      {:else}
        <img class="logo" src={LOCKUP} alt="lexe.cloud" />
      {/if}
    </Link>
    <nav aria-label="Main">
      {#if session.account?.admin}
        <Link href="/admin" class="nav-link" aria-current={current("/admin")}
          >Admin</Link
        >
      {/if}
      {#if router.path === "/"}
        <Link href="/app" class="button"
          >{signedIn() ? "Your desktop" : "Sign in"}</Link
        >
      {:else}
        <Link href="/app" class="nav-link" aria-current={current("/app")}
          >Your desktop</Link
        >
      {/if}
    </nav>
  </div>
</header>

<main id="main" class="wrap">
  {@render children()}
</main>

<footer class="site-footer">
  <div class="wrap">
    <img class="logo small" src={LOCKUP} alt="lexe.cloud" />
    <nav aria-label="Footer">
      <Link href="/verify">Verify</Link>
      <Link href="/transparency">Transparency</Link>
      <a href="https://lexe.app" target="_blank" rel="noopener noreferrer"
        >By Lexe</a
      >
    </nav>
  </div>
</footer>
