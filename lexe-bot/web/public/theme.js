// Sets `data-theme`, "light" or "dark", on <html>, which app.css colours by:
// the theme chosen in Settings, "Appearance", which src/lib/device.svelte.ts
// keeps, or else the system's, followed as it changes. A module script runs
// only once the page has parsed, after a first paint in the wrong colours, so
// this is a classic script in <head>.
(() => {
  const KEY = "lexe-bot:theme";
  const system = matchMedia("(prefers-color-scheme: dark)");
  const metas = document.querySelectorAll('meta[name="theme-color"]');

  /** The stored choice: "light", "dark", or anything else for the system's. */
  function stored() {
    try {
      return localStorage.getItem(KEY);
    } catch {
      // Storage is off, so the system's theme holds until one is chosen.
      return null;
    }
  }

  let chosen = stored();
  function apply() {
    const theme =
      chosen === "light" || chosen === "dark"
        ? chosen
        : system.matches
          ? "dark"
          : "light";
    document.documentElement.dataset.theme = theme;
    // The browser's bar, in the page's colour.
    for (const meta of metas) {
      meta.media = meta.dataset.theme === theme ? "all" : "not all";
    }
  }

  apply();
  system.addEventListener("change", apply);
  // Chosen in Settings, here or in another tab.
  addEventListener(KEY, (e) => {
    chosen = e.detail;
    apply();
  });
  addEventListener("storage", (e) => {
    if (e.key !== KEY && e.key !== null) return;
    chosen = stored();
    apply();
  });
})();
