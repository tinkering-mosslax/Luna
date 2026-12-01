// The bar over a widget's page: Back tucks the page away (it keeps playing) and brings the
// widget back.
(() => {
  const page = window.__LUNA_PAGE || {};
  // light or dark, as chosen in Settings (or as Windows is set); Luna calls this when it changes
  const systemDark = matchMedia("(prefers-color-scheme: dark)");
  let choice = page.theme || "system";
  const apply = () => (document.documentElement.dataset.theme = (choice === "system" ? systemDark.matches : choice === "dark") ? "dark" : "light");
  window.__lunaTheme = (c) => ((choice = c || "system"), apply());
  systemDark.addEventListener("change", apply);
  apply();
  document.getElementById("title").textContent = page.name || page.site || "";
  const back = () => window.__TAURI_INTERNALS__.invoke("widget_back", { label: page.label }).catch(() => {});
  document.getElementById("back").addEventListener("click", back);
  document.addEventListener("keydown", (e) => e.key === "Escape" && back());
})();
