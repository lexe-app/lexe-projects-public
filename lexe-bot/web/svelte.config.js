/** @type {import("@sveltejs/vite-plugin-svelte").SvelteConfig} */
export default {
  // Runes everywhere, so that Svelte 4's syntax fails the build.
  compilerOptions: { runes: true },
};
