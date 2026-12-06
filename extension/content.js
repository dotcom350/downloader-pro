// Downloader Pro - shows a "Download" button over videos on the page (a small
// download icon at the corner when there are many videos or the video is small).
// On YouTube's watch page the button goes below the video, next to Like and
// Share. After a video is sent, its button shows how far the download has got.
// Everything is drawn inside closed shadow roots so pages can't restyle it.
(() => {
  if (window.__descargadorLoaded) return;
  window.__descargadorLoaded = true;
  const I = window.DESC_I18N;

  // Pages such as YouTube only accept HTML through a Trusted Types policy
  // (without one, nothing could be drawn there).
  const TT = (() => {
    try {
      return window.trustedTypes && window.trustedTypes.createPolicy
        ? window.trustedTypes.createPolicy("downloader-pro", { createHTML: (s) => s })
        : null;
    } catch (e) {
      return null;
    }
  })();
  const html = (s) => (TT ? TT.createHTML(s) : s);

  let detected = 0;
  let showButton = true;
  let showProgress = true;
  let ytPlace = "below";
  let lang = "en";
  let theme = "light";
  let t = I.translator(lang);
  const buttons = new Map(); // video element -> { host, apply, setCompact, showState, key }
  // From this many videos on screen, each gets only a small icon.
  const MANY = 3;

  const FONT = '"Inter", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif';
  const TOKENS = {
    light: { surface: "#FFFFFF", border: "#E2E4ED", text: "#111218", muted: "#5F6374", hover: "#E0E3FF", hoverText: "#1B2FE0", ok: "#0B6B37", okBg: "#D7F8E3", bad: "#B42323", badBg: "#FFE2E2", shadow: "0 12px 32px rgba(17,18,24,.16)" },
    dark: { surface: "#17171F", border: "#32323E", text: "#F5F5FA", muted: "#ACADBD", hover: "#292655", hoverText: "#FFFFFF", ok: "#5BE39A", okBg: "#123C29", bad: "#FF7F7F", badBg: "#4A171C", shadow: "0 12px 32px rgba(0,0,0,.5)" },
  };
  const ic = (name) => (window.REICON && REICON[name]) || "";

  function vars() {
    const k = TOKENS[theme] || TOKENS.light;
    return `--surface:${k.surface};--border:${k.border};--text:${k.text};--muted:${k.muted};--hover:${k.hover};--hover-text:${k.hoverText};` +
      `--ok:${k.ok};--ok-bg:${k.okBg};--bad:${k.bad};--bad-bg:${k.badBg};--shadow:${k.shadow};color-scheme:${theme};`;
  }

  function label(item) {
    if (item.type === "youtube") return t("item.youtube_menu");
    const kind = item.type === "hls" ? t("item.live_streaming") : item.type.split("/").pop().toUpperCase();
    let name = "";
    try {
      name = decodeURIComponent(new URL(item.url).pathname.split("/").pop() || "");
    } catch (e) {}
    return [kind, I.fmtSize(lang, item.size), name.slice(0, 40)].filter(Boolean).join(" · ");
  }

  function resultText(r) {
    if (!r) return t("send.extension");
    if (r.ok) return t("send.sent");
    if (r.code === "closed") return t("send.closed");
    if (r.code === "status") return t("send.status", { code: r.status });
    return t("send.failed");
  }

  function toast(text, error) {
    const host = document.createElement("div");
    const root = host.attachShadow({ mode: "closed" });
    root.innerHTML = html(`
      <style>
        .t{position:fixed;right:20px;bottom:20px;z-index:2147483647;display:flex;align-items:center;gap:10px;max-width:380px;
           font:600 13.5px/1.4 ${FONT};padding:12px 16px 12px 12px;border-radius:16px;background:var(--surface);color:var(--text);
           border:1px solid var(--border);box-shadow:var(--shadow);animation:in .15s ease-out}
        .i{width:28px;height:28px;border-radius:9px;display:grid;place-items:center;flex:none;background:var(--ok-bg);color:var(--ok)}
        .t.e .i{background:var(--bad-bg);color:var(--bad)}
        .i svg{width:17px;height:17px}
        @keyframes in{from{opacity:0;transform:translateY(6px)}}
        @media (prefers-reduced-motion: reduce){.t{animation:none}}
      </style>
      <div class="t${error ? " e" : ""}" role="status" aria-live="polite" style="${vars()}"><span class="i"></span><span class="m"></span></div>`);
    root.querySelector(".i").innerHTML = html(ic(error ? "alert-triangle" : "check-circle"));
    root.querySelector(".m").textContent = text;
    document.documentElement.appendChild(host);
    setTimeout(() => host.remove(), 4000);
  }

  // ------------------------------------------------------------ progress

  // What the app reports (GET /status through the service worker), what was
  // sent from this page and is being followed, and the last state seen of each.
  let statusList = [];
  const tracked = new Map(); // key -> when it was sent
  const sending = new Set();
  const finals = new Map(); // key -> last state seen

  // The same video gets the same key whatever the link looks like
  // (YouTube: its id; otherwise the address).
  function keyOf(u) {
    if (!u) return "";
    try {
      const x = new URL(u, location.href);
      if (/(^|\.)youtube(-nocookie)?\.com$/.test(x.hostname) || x.hostname === "youtu.be") {
        const m = x.pathname.match(/^\/(?:shorts|embed|live)\/([\w-]{6,})/);
        const v = x.searchParams.get("v") || (m && m[1]) || (x.hostname === "youtu.be" ? x.pathname.slice(1) : "");
        if (v) return "yt:" + v;
      }
      return x.href;
    } catch (e) {
      return u;
    }
  }

  function stateFor(key) {
    if (!key || !showProgress) return null;
    if (sending.has(key)) return { kind: "sending" };
    const yt = key.startsWith("yt:");
    const d = statusList.find((x) => keyOf(x.url) === key || (yt && x.page && keyOf(x.page) === key));
    if (d) {
      const frac = typeof d.progress === "number" ? Math.max(0, Math.min(1, d.progress)) : null;
      const kind = { complete: "done", error: "failed", paused: "paused", queued: "queued" }[d.state] || "running";
      const st = { kind, frac: kind === "done" ? 1 : frac, name: d.name || "" };
      finals.set(key, st);
      return st;
    }
    if (tracked.has(key)) return { kind: "waiting" };
    return finals.get(key) || null;
  }

  function pct(frac) {
    return new Intl.NumberFormat(lang, { style: "percent", maximumFractionDigits: 0 }).format(frac);
  }

  function stateText(st) {
    switch (st.kind) {
      case "sending":
        return t("progress.sending");
      case "waiting":
        return t("progress.waiting");
      case "queued":
        return t("progress.queued");
      case "paused":
        return t("progress.paused");
      case "done":
        return t("progress.done");
      case "failed":
        return t("progress.failed");
      default:
        return typeof st.frac === "number" ? pct(st.frac) : t("progress.running");
    }
  }

  function stateTip(st) {
    if (!st) return t("overlay.download");
    if (st.kind === "waiting") return t("progress.waiting_tip");
    return st.name ? t("progress.tip", { name: st.name, pct: stateText(st) }) : stateText(st);
  }

  function askStatus() {
    return new Promise((done) => {
      try {
        chrome.runtime.sendMessage({ type: "status" }, (r) => done(chrome.runtime.lastError ? null : r));
      } catch (e) {
        done(null); // the extension was reloaded: this page keeps the old script
      }
    });
  }

  async function pollStatus() {
    const r = await askStatus();
    if (!r || !r.ok) return;
    statusList = r.downloads || [];
    const now = Date.now();
    for (const [key, since] of tracked) {
      const st = stateFor(key);
      if ((st && (st.kind === "done" || st.kind === "failed")) || now - since > 20 * 60 * 1000) tracked.delete(key);
    }
    refresh();
  }

  // Was this page's video sent already (from the panel, the right-click menu,
  // or before the page was reloaded)? Then follow it too.
  async function checkPage() {
    if (!showProgress) return;
    const r = await askStatus();
    if (!r || !r.ok) return;
    statusList = r.downloads || [];
    const keys = new Set([keyOf(youtubeUrl() || "")]);
    for (const v of buttons.keys()) keys.add(keyOf(v.currentSrc || v.src || ""));
    for (const d of statusList) {
      const k = [keyOf(d.url), keyOf(d.page)].find((x) => x && keys.has(x));
      if (k && d.state !== "complete" && d.state !== "error") tracked.set(k, Date.now());
    }
    refresh();
  }

  setInterval(() => {
    if (showProgress && tracked.size && document.visibilityState === "visible") pollStatus();
  }, 1500);

  function refresh() {
    for (const [v, b] of buttons) b.showState(stateFor(keyForButton(v, b)));
    if (yt) yt.apply();
  }

  // ------------------------------------------------------------ sending

  function send(item, button) {
    let title = document.title || "";
    if (item.type === "youtube") {
      const h = document.querySelector("h1.ytd-watch-metadata, h1.title, #title h1");
      if (h && h.textContent.trim()) title = h.textContent.trim();
    }
    const key = keyOf(item.url);
    if (button) button.key = key;
    sending.add(key);
    refresh();
    const full = { url: item.url, type: item.type, size: item.size, title, page: location.href };
    chrome.runtime.sendMessage({ type: "send", item: full }, (r) => {
      sending.delete(key);
      if (chrome.runtime.lastError) {
        refresh();
        return toast(t("send.extension"), true);
      }
      if (r && r.ok) {
        tracked.set(key, Date.now());
        finals.delete(key);
      }
      toast(resultText(r), !(r && r.ok));
      refresh();
    });
  }

  // YouTube: the page address is what the app needs (it uses the yt-dlp helper).
  function youtubeUrl() {
    const host = location.hostname;
    if (!/(^|\.)youtube(-nocookie)?\.com$/.test(host)) return null;
    const p = location.pathname;
    const v = new URLSearchParams(location.search).get("v");
    if (p === "/watch" && v) return "https://www.youtube.com/watch?v=" + v;
    let m = p.match(/^\/(shorts|embed|live)\/([\w-]{6,})/);
    if (m) return m[1] === "shorts" ? "https://www.youtube.com/shorts/" + m[2] : "https://www.youtube.com/watch?v=" + m[2];
    return null;
  }

  function keyForButton(video, b) {
    const yt = youtubeUrl();
    if (yt) return keyOf(yt);
    return b.key || keyOf(video.currentSrc || video.src || "");
  }

  function candidates(video, cb) {
    const yt = youtubeUrl();
    if (yt) {
      cb([{ url: yt, type: "youtube", size: null }]);
      return;
    }
    chrome.runtime.sendMessage({ type: "list" }, (r) => {
      const list = (r && r.items) || [];
      const src = video.currentSrc || video.src || "";
      if (/^https?:/i.test(src) && !list.some((x) => x.url === src)) {
        list.unshift({ url: src, type: video.tagName === "AUDIO" ? "audio" : "video/mp4", size: null });
      }
      cb(list);
    });
  }

  // ------------------------------------------------------------ button over a video

  function makeButton(video) {
    const host = document.createElement("div");
    host.style.cssText = "position:fixed;z-index:2147483646;top:0;left:0;display:none";
    const root = host.attachShadow({ mode: "closed" });
    root.innerHTML = html(`
      <style>
        .w{position:relative;font:13px/1.4 ${FONT}}
        .b{--f:0%;display:flex;align-items:center;gap:6px;font:600 13px ${FONT};color:#fff;height:32px;padding:0 16px;
           background:#1B2FE0;border:1px solid rgba(255,255,255,.28);border-radius:999px;
           cursor:pointer;box-shadow:0 4px 14px rgba(0,0,0,.35);white-space:nowrap;transition:filter .15s}
        .b:hover{filter:brightness(1.15)}
        .b:focus-visible,.i:focus-visible,.x:focus-visible{outline:2px solid #8C9BFF;outline-offset:2px}
        .b svg{width:17px;height:17px;flex:none;display:none}
        .w.p .b{background:linear-gradient(90deg,#0F7A45 var(--f),#1B2FE0 var(--f));font-variant-numeric:tabular-nums}
        .w[data-kind=done] .b{background:#0F7A45}
        .w[data-kind=failed] .b{background:#B42323}
        .w.c .b{width:30px;height:30px;padding:0;justify-content:center}
        .w.c.p .b{background:conic-gradient(#5BE39A var(--f),#1B2FE0 0)}
        .w.c[data-kind=done] .b{background:#0F7A45}
        .w.c .b svg{display:block}
        .w.c .lbl{display:none}
        .w.c .x{display:none}
        .m{position:absolute;right:0;top:40px;background:var(--surface);border:1px solid var(--border);border-radius:16px;padding:6px;
           min-width:320px;max-width:420px;box-shadow:var(--shadow);display:none}
        .i{display:flex;align-items:center;gap:10px;color:var(--text);padding:10px 12px;border-radius:11px;cursor:pointer;border:0;background:none;width:100%;text-align:left;font:inherit}
        .i svg{width:18px;height:18px;color:var(--muted);flex:none}
        .i:hover,.i:focus-visible{background:var(--hover);color:var(--hover-text)}
        .i:hover svg{color:var(--hover-text)}
        .e{color:var(--muted);padding:10px 12px;line-height:1.45}
        .x{position:absolute;right:-7px;top:-7px;width:18px;height:18px;border-radius:50%;border:1px solid var(--border);
           background:var(--surface);color:var(--text);cursor:pointer;padding:3px;display:grid;place-items:center;box-shadow:var(--shadow);
           opacity:0;transition:opacity .15s}
        .w:hover .x,.x:focus-visible{opacity:1}
        .x svg{width:10px;height:10px}
        @media (prefers-reduced-motion: reduce){.b,.x{transition:none}}
      </style>
      <div class="w">
        <button class="b" type="button"><span class="ic"></span><span class="lbl"></span></button>
        <button class="x" type="button"></button>
        <div class="m" role="menu"></div>
      </div>`);
    root.querySelector(".b .ic").outerHTML = html(ic("download2"));
    root.querySelector(".x").innerHTML = html(ic("x"));
    const wrap = root.querySelector(".w");
    const btn = root.querySelector(".b");
    const lbl = root.querySelector(".lbl");
    const close = root.querySelector(".x");
    const menu = root.querySelector(".m");
    const me = { host, key: "", state: null };
    function showState(st) {
      me.state = st;
      wrap.classList.toggle("p", !!st);
      wrap.dataset.kind = st ? st.kind : "";
      const frac = st && typeof st.frac === "number" ? st.frac : 0;
      btn.style.setProperty("--f", (frac * 100).toFixed(1) + "%");
      lbl.textContent = st ? stateText(st) : t("overlay.download");
      btn.title = stateTip(st);
      btn.setAttribute("aria-label", stateTip(st));
    }
    function apply() {
      wrap.style.cssText = vars();
      close.title = t("overlay.hide");
      close.setAttribute("aria-label", t("overlay.hide"));
      showState(me.state);
    }
    me.apply = apply;
    me.showState = showState;
    me.setCompact = (on) => wrap.classList.toggle("c", on);
    apply();
    close.addEventListener("click", (e) => {
      e.stopPropagation();
      host.dataset.hidden = "1";
      host.style.display = "none";
    });
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      if (menu.style.display === "block") {
        menu.style.display = "none";
        return;
      }
      candidates(video, (list) => {
        if (list.length === 1) {
          send(list[0], me);
          return;
        }
        menu.replaceChildren();
        if (!list.length) {
          const d = document.createElement("div");
          d.className = "e";
          d.textContent = t("overlay.not_detected");
          menu.appendChild(d);
        }
        for (const item of list) {
          const d = document.createElement("button");
          d.type = "button";
          d.className = "i";
          d.setAttribute("role", "menuitem");
          const span = document.createElement("span");
          span.innerHTML = html(ic(/^audio/.test(item.type) ? "music-note" : "video"));
          if (span.firstChild) d.appendChild(span.firstChild);
          d.appendChild(document.createTextNode(label(item)));
          d.title = item.url;
          d.addEventListener("click", (ev) => {
            ev.stopPropagation();
            menu.style.display = "none";
            send(item, me);
          });
          menu.appendChild(d);
        }
        menu.style.display = "block";
        const first = menu.querySelector(".i");
        if (first) first.focus();
      });
    });
    root.addEventListener("keydown", (e) => {
      if (e.key === "Escape") menu.style.display = "none";
    });
    document.documentElement.appendChild(host);
    return me;
  }

  // ------------------------------------------------------------ YouTube: below the video

  let yt = null; // { host, apply }

  function ytTarget() {
    return (
      document.querySelector("ytd-watch-metadata #top-level-buttons-computed") ||
      document.querySelector("#menu-container #top-level-buttons-computed") ||
      document.querySelector("ytd-video-primary-info-renderer #top-level-buttons-computed")
    );
  }

  function makeYtButton() {
    const host = document.createElement("span");
    host.style.cssText = "display:inline-flex;align-items:center;margin-left:8px;flex:none";
    const root = host.attachShadow({ mode: "closed" });
    root.innerHTML = html(`
      <style>
        .b{--f:0%;position:relative;overflow:hidden;display:inline-flex;align-items:center;gap:6px;height:36px;padding:0 16px 0 12px;
           border:0;border-radius:18px;cursor:pointer;white-space:nowrap;font:500 14px/36px Roboto,Arial,sans-serif;
           color:var(--fg);background:var(--bg);font-variant-numeric:tabular-nums}
        .b:hover{background:var(--hov)}
        .b:focus-visible{outline:2px solid #3EA6FF;outline-offset:2px}
        .f{position:absolute;left:0;top:0;bottom:0;width:var(--f);background:var(--fill);transition:width .4s}
        .b[data-kind=done] .f{background:var(--ok-bg)}
        .b[data-kind=done]{color:var(--ok)}
        .b[data-kind=failed]{color:var(--bad)}
        img,.l{position:relative}
        img{width:20px;height:20px;border-radius:5px}
        @media (prefers-reduced-motion: reduce){.f{transition:none}}
      </style>
      <button class="b" type="button"><span class="f"></span><img alt=""><span class="l"></span></button>`);
    const btn = root.querySelector(".b");
    const l = root.querySelector(".l");
    root.querySelector("img").src = chrome.runtime.getURL("icons/logo32.png");
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      e.preventDefault();
      const u = youtubeUrl();
      if (u) send({ url: u, type: "youtube", size: null }, null);
    });
    function apply() {
      // YouTube marks its dark theme on <html dark>.
      const dark = document.documentElement.hasAttribute("dark");
      btn.style.cssText = dark
        ? "--fg:#f1f1f1;--bg:rgba(255,255,255,.1);--hov:rgba(255,255,255,.2);--fill:rgba(62,166,255,.32);--ok:#5BE39A;--ok-bg:rgba(91,227,154,.18);--bad:#FF7F7F"
        : "--fg:#0f0f0f;--bg:rgba(0,0,0,.05);--hov:rgba(0,0,0,.1);--fill:rgba(6,95,212,.2);--ok:#0B6B37;--ok-bg:rgba(11,107,55,.14);--bad:#B42323";
      const st = stateFor(keyOf(youtubeUrl() || ""));
      const frac = st && typeof st.frac === "number" ? st.frac : 0;
      btn.style.setProperty("--f", (frac * 100).toFixed(1) + "%");
      btn.dataset.kind = st ? st.kind : "";
      l.textContent = st ? stateText(st) : t("overlay.download");
      const tip = st ? stateTip(st) : t("menu.context");
      btn.title = tip;
      btn.setAttribute("aria-label", tip);
    }
    return { host, apply };
  }

  // Returns true when the button is below the video (then the player has no
  // button over it).
  function placeYt() {
    const want = showButton && ytPlace === "below" && location.pathname === "/watch" && !!youtubeUrl();
    if (!want) {
      if (yt) yt.host.remove();
      return false;
    }
    const target = ytTarget();
    if (!target) return false;
    if (!yt) yt = makeYtButton();
    // YouTube redraws this row when it changes video: put the button back.
    if (yt.host.parentNode !== target) target.appendChild(yt.host);
    yt.apply();
    return true;
  }

  // ------------------------------------------------------------ placing

  function place() {
    const below = placeYt();
    for (const v of document.querySelectorAll("video, audio")) {
      if (!buttons.has(v)) {
        buttons.set(v, makeButton(v));
        if (showProgress && youtubeUrl() === null) checkPageSoon();
      }
    }
    const shown = [];
    for (const [v, b] of buttons) {
      const host = b.host;
      if (!v.isConnected) {
        host.remove();
        buttons.delete(v);
        continue;
      }
      const r = v.getBoundingClientRect();
      const direct = /^https?:/i.test(v.currentSrc || v.src || "");
      const fits = r.width >= 120 && r.height >= 68;
      // The button sits at the video's top corner: once that corner scrolls
      // away it would float over the page's header, so it hides instead.
      const onScreen = r.top >= -2 && r.top < innerHeight - 40 && r.right > 0 && r.left < innerWidth;
      const player = below && !!v.closest("#movie_player, ytd-player");
      const show = showButton && !player && host.dataset.hidden !== "1" && onScreen && (fits || v.tagName === "AUDIO") && (detected > 0 || direct || !!youtubeUrl());
      if (show) shown.push([v, b, r]);
      else host.style.display = "none";
    }
    // Many videos (a feed or a grid), or a small one: just an icon at the corner.
    const many = shown.filter(([v]) => v.tagName === "VIDEO").length >= MANY;
    for (const [v, b, r] of shown) {
      const compact = many || (v.tagName === "VIDEO" && (r.width < 360 || r.height < 200));
      b.setCompact(compact);
      const host = b.host;
      host.style.display = "block";
      const gap = compact ? 6 : 10;
      const w = host.offsetWidth || 30;
      host.style.top = Math.max(4, r.top + gap) + "px";
      host.style.left = Math.max(4, Math.min(innerWidth - w - 4, r.right - w - gap)) + "px";
    }
  }

  let checkTimer = 0;
  function checkPageSoon() {
    clearTimeout(checkTimer);
    checkTimer = setTimeout(checkPage, 800);
  }

  // Language, theme, the "button over videos" switch, where the YouTube
  // button goes and whether buttons show the progress.
  async function loadPrefs() {
    const p = await I.prefs();
    lang = I.resolveLang(p);
    theme = I.resolveTheme(p);
    t = I.translator(lang);
    showButton = p.showButton !== false;
    showProgress = p.showProgress !== false;
    ytPlace = p.ytPlace === "over" ? "over" : "below";
    for (const b of buttons.values()) b.apply();
    place();
    refresh();
  }

  chrome.runtime.onMessage.addListener((msg) => {
    if (msg.type === "media-count") {
      detected = msg.count;
      place();
    } else if (msg.type === "toast") {
      toast(resultText(msg.result), !(msg.result && msg.result.ok));
      if (msg.result && msg.result.ok) checkPageSoon();
    }
  });

  chrome.runtime.sendMessage({ type: "list" }, (r) => {
    if (!chrome.runtime.lastError && r && r.items) detected = r.items.length;
  });
  chrome.storage.onChanged.addListener(() => loadPrefs());
  if (window.matchMedia) window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => loadPrefs());
  // YouTube changes video without loading a new page.
  document.addEventListener("yt-navigate-finish", () => {
    place();
    checkPageSoon();
  });
  loadPrefs().then(checkPage);
  addEventListener("scroll", place, { passive: true, capture: true });
  addEventListener("resize", place);
  setInterval(place, 1000);
  place();
})();
