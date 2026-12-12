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
    <Link href="/" class="home" aria-label="lexe.cloud home"
      ><img class="logo" src={LOCKUP} alt="lexe.cloud" /></Link
    >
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
