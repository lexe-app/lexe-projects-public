<script lang="ts">
import { type Component, onMount } from "svelte";
import { errorMessage } from "./lib/api";
import { router } from "./lib/router.svelte";
import Shell from "./lib/Shell.svelte";
import { loadSession } from "./lib/session.svelte";
import Admin from "./routes/admin/Admin.svelte";
import AppPage from "./routes/app/AppPage.svelte";
import DesktopPage from "./routes/app/desktop/DesktopPage.svelte";
import CodePage from "./routes/code/CodePage.svelte";
import ConnectReturn from "./routes/connect/ConnectReturn.svelte";
import Landing from "./routes/Landing.svelte";
import NotFound from "./routes/NotFound.svelte";
import Transparency from "./routes/transparency/Transparency.svelte";
import Verify from "./routes/verify/Verify.svelte";

interface Route {
  page: Component;
  title: string;
}

const ROUTES: Record<string, Route> = {
  "/": { page: Landing, title: "A private computer for AI agents" },
  "/app": { page: AppPage, title: "Your desktop" },
  "/app/desktop": { page: DesktopPage, title: "Open your desktop" },
  "/admin": { page: Admin, title: "Admin" },
  "/code": { page: CodePage, title: "Your code" },
  "/connect/return": { page: ConnectReturn, title: "Connect your Lexe wallet" },
  "/transparency": { page: Transparency, title: "Transparency" },
  "/verify": { page: Verify, title: "Verify" },
};
const NOT_FOUND: Route = { page: NotFound, title: "Not found" };

const route = $derived(ROUTES[router.path] ?? NOT_FOUND);

let loadError = $state("");

onMount(() => {
  loadSession().catch((e) => (loadError = errorMessage(e)));
});

$effect(() => {
  document.title = `${route.title} · lexe.cloud`;
});
</script>

<Shell>
  {#if loadError && router.path !== "/"}
    <p class="error" role="alert">{loadError}</p>
  {:else}
    <route.page />
  {/if}
</Shell>
