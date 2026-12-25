// Runs before the first paint (a file, not inline, so the strict CSP needs no exception).
// Light or dark only; anything else, including the old "system", means light (DEFAULT_THEME in theme-service.ts).
(function () {
  var theme = "light";
  try {
    var saved = window.localStorage.getItem("copyhare.theme");
    if (saved === "light" || saved === "dark") theme = saved;
  } catch (e) {
    /* storage unavailable: light */
  }
  document.documentElement.setAttribute("data-theme", theme);
})();
