// The bar over a widget's page: Back tucks the page away (it keeps playing) and brings the
// widget back.
(() => {
  const page = window.__LUNA_PAGE || {};
  document.getElementById("title").textContent = page.name || page.site || "";
  const back = () => window.__TAURI_INTERNALS__.invoke("widget_back", { label: page.label }).catch(() => {});
  document.getElementById("back").addEventListener("click", back);
  document.addEventListener("keydown", (e) => e.key === "Escape" && back());
})();
