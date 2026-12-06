// Popup: connection to the app, what this tab plays, and quick settings.
(async () => {
  "use strict";
  const I = self.DESC_I18N;
  const p = await I.prefs();
  const lang = I.resolveLang(p);
  const t = I.translator(lang);
  I.localizePage(t, lang, I.resolveTheme(p));

  const $ = (id) => document.getElementById(id);
  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  }
  function icon(name) {
    const span = el("span");
    span.innerHTML = REICON[name] || "";
    return span.firstChild || span;
  }

  $("settings").appendChild(icon("settings"));
  $("settings").addEventListener("click", () => chrome.runtime.openOptionsPage());
  $("version").textContent = "v" + chrome.runtime.getManifest().version;

  // Connection state: Connecting → Connected / Disconnected / App unavailable.
  function showState(state) {
    const chip = $("status");
    chip.dataset.state = state;
    chip.querySelector(".label").textContent = t("state." + state);
    chip.title = state === "connecting" ? "" : t("state." + state + "_tip");
    const banner = $("banner");
    banner.replaceChildren();
    banner.hidden = state === "connected" || state === "connecting";
    if (banner.hidden) return;
    const kind = state === "unavailable" ? "unavailable" : "disconnected";
    banner.className = "banner " + (kind === "unavailable" ? "bad" : "warn");
    banner.appendChild(icon("alert-triangle"));
    const body = el("div");
    body.appendChild(el("b", "", t("banner." + kind + "_title")));
    body.appendChild(el("p", "", t("banner." + kind + "_body")));
    const retry = el("button", "btn secondary");
    retry.appendChild(icon("retry"));
    retry.appendChild(document.createTextNode(t("common.retry")));
    retry.addEventListener("click", check);
    body.appendChild(retry);
    banner.appendChild(body);
  }
  function check() {
    showState("connecting");
    chrome.runtime.sendMessage({ type: "ping" }, (r) => {
      showState(chrome.runtime.lastError || !r ? "unavailable" : r.state);
    });
  }
  check();

  const toggle = $("showButton");
  toggle.checked = p.showButton;
  toggle.addEventListener("change", () => chrome.storage.sync.set({ showButton: toggle.checked }));

  function setMsg(ok, text) {
    const m = $("msg");
    m.className = ok ? "ok" : "bad";
    m.replaceChildren(icon(ok ? "check-circle" : "alert-triangle"), document.createTextNode(text));
  }
  function errorText(r) {
    if (!r) return t("send.extension");
    if (r.code === "closed") return t("send.closed");
    if (r.code === "status") return t("send.status", { code: r.status });
    return t("send.failed");
  }

  function nameOf(url) {
    try {
      return decodeURIComponent(new URL(url).pathname.split("/").pop()) || new URL(url).host;
    } catch (e) {
      return url;
    }
  }
  function youtubeOf(href) {
    try {
      const u = new URL(href);
      if (!/(^|\.)youtube\.com$/.test(u.hostname)) return null;
      const v = u.searchParams.get("v");
      if (u.pathname === "/watch" && v) return "https://www.youtube.com/watch?v=" + v;
      const m = u.pathname.match(/^\/shorts\/([\w-]{6,})/);
      return m ? "https://www.youtube.com/shorts/" + m[1] : null;
    } catch (e) {
      return null;
    }
  }

  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab) return;
  chrome.runtime.sendMessage({ type: "list", tabId: tab.id }, (r) => {
    const ul = $("list");
    const items = (r && r.items) || [];
    const yt = youtubeOf(tab.url || "");
    if (yt) items.unshift({ url: yt, type: "youtube", size: null });
    if (!items.length) {
      const empty = el("div", "empty");
      const art = el("div", "art");
      art.appendChild(icon("video-play"));
      empty.append(art, el("b", "", t("popup.empty_title")), el("span", "", t("popup.empty_body")));
      ul.replaceWith(empty);
      return;
    }
    const pageTitle = (tab.title || "").replace(/ - YouTube$/, "");
    for (const item of items) {
      const li = el("li");
      const isYt = item.type === "youtube";
      const isHls = item.type === "hls";
      const isAudio = /^audio/.test(item.type);
      const tile = el("div", "tile " + (isYt ? "yt" : isHls ? "hls" : isAudio ? "audio" : "video"));
      tile.appendChild(icon(isYt ? "video-play" : isAudio ? "music-note" : "video"));
      const box = el("div", "t");
      const name = isYt ? pageTitle || t("item.youtube") : isHls ? pageTitle || nameOf(item.url) : nameOf(item.url);
      const n = el("div", "n", name);
      n.title = item.url;
      const kind = isHls ? t("item.streaming") : item.type;
      const sub = isYt ? t("item.youtube_sub") : kind + " · " + (I.fmtSize(lang, item.size) || t("item.size_unknown"));
      box.append(n, el("div", "s", sub));
      const b = el("button", "btn primary");
      b.appendChild(icon("download2"));
      b.appendChild(document.createTextNode(t("popup.download")));
      b.setAttribute("aria-label", t("popup.download_named", { name }));
      b.addEventListener("click", () => {
        b.disabled = true;
        const full = { url: item.url, type: item.type, size: item.size, title: tab.title || "", page: tab.url || "" };
        chrome.runtime.sendMessage({ type: "send", item: full }, (res) => {
          b.disabled = false;
          if (res && res.ok) setMsg(true, t("send.sent"));
          else setMsg(false, errorText(res));
          if (res && !res.ok && res.code === "closed") showState("unavailable");
        });
      });
      li.append(tile, box, b);
      ul.appendChild(li);
    }
  });
})();
