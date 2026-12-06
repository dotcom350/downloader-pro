// Settings page: connection, language, theme and the button over videos.
(async () => {
  "use strict";
  const I = self.DESC_I18N;
  const $ = (id) => document.getElementById(id);
  let t;
  let lastState = "connecting";

  function icon(name) {
    const span = document.createElement("span");
    span.innerHTML = REICON[name] || "";
    return span.firstChild || span;
  }

  async function render() {
    const p = await I.prefs();
    const lang = I.resolveLang(p);
    t = I.translator(lang);
    I.localizePage(t, lang, I.resolveTheme(p));
    document.title = t("options.title");
    $("lang").value = p.lang;
    $("theme").value = p.theme;
    $("showButton").checked = p.showButton;
    $("ytPlace").value = p.ytPlace === "over" ? "over" : "below";
    $("showProgress").checked = p.showProgress !== false;
    $("check").replaceChildren(icon("retry"), document.createTextNode(t("options.check_again")));
    $("version").textContent = "Downloader Pro " + chrome.runtime.getManifest().version;
    showState(lastState, p.appVersion);
  }

  function showState(state, appVersion) {
    lastState = state;
    const chip = $("status");
    chip.dataset.state = state;
    chip.querySelector(".label").textContent = t("state." + state);
    let detail = t("options.connection_body");
    if (state === "connected" && appVersion) detail += " " + t("options.version", { version: appVersion });
    else if (state !== "connecting") detail = t("state." + state + "_tip") + " " + detail;
    $("conn-detail").textContent = detail;
  }

  function check() {
    showState("connecting");
    chrome.runtime.sendMessage({ type: "ping" }, async (r) => {
      const l = await chrome.storage.local.get({ appVersion: "" });
      showState(chrome.runtime.lastError || !r ? "unavailable" : r.state, l.appVersion);
    });
  }

  let savedTimer;
  function saved() {
    const s = $("saved");
    s.replaceChildren(icon("check-circle"), document.createTextNode(t("options.saved")));
    s.classList.add("on");
    clearTimeout(savedTimer);
    savedTimer = setTimeout(() => s.classList.remove("on"), 1600);
  }

  $("welcome").classList.toggle("on", new URLSearchParams(location.search).has("welcome"));
  $("lang").addEventListener("change", async (e) => {
    await chrome.storage.sync.set({ lang: e.target.value });
    saved();
  });
  $("theme").addEventListener("change", async (e) => {
    await chrome.storage.sync.set({ theme: e.target.value });
    saved();
  });
  $("showButton").addEventListener("change", async (e) => {
    await chrome.storage.sync.set({ showButton: e.target.checked });
    saved();
  });
  $("ytPlace").addEventListener("change", async (e) => {
    await chrome.storage.sync.set({ ytPlace: e.target.value });
    saved();
  });
  $("showProgress").addEventListener("change", async (e) => {
    await chrome.storage.sync.set({ showProgress: e.target.checked });
    saved();
  });
  $("check").addEventListener("click", check);
  // Changes from the popup, the app (language/theme) or the system.
  chrome.storage.onChanged.addListener(() => render());
  if (window.matchMedia) window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => render());

  await render();
  check();
})();
