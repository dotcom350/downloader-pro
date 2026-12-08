// Downloader Pro - shows a "Download" button over videos on the page (a small
// download icon at the corner when there are many videos or the video is small).
// On YouTube's watch page the button goes below the video, next to Like and
// Share. After a video is sent, its button shows how far the download has got.
//
// The page can't change these buttons:
// - Each one is an element with a random tag name inside a closed shadow root.
//   Its own look ("all: initial" plus what it needs) is set from inside, with
//   ":host { ... !important }": in CSS that beats every rule of the page and
//   even !important styles the page's scripts put on the element. If the page
//   removes it, it is put back.
// - What it shows is built with DOM calls and constructed style sheets: no
//   innerHTML, so it doesn't depend on the page's Trusted Types or Content
//   Security Policy either.
// - This script runs before the page's own scripts and listens first: clicks
//   and keys on the buttons never reach the page (they don't pause its video),
//   and the page can neither block them nor fake them.
(() => {
  if (window.__descargadorLoaded) return;
  window.__descargadorLoaded = true;
  const I = window.DESC_I18N;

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

  // Fonts the page can't redefine with @font-face (generic families).
  const FONT = "system-ui, sans-serif";
  const TOKENS = {
    light: { surface: "#FFFFFF", border: "#E2E4ED", text: "#111218", muted: "#5F6374", hover: "#E0E3FF", hoverText: "#1B2FE0", ok: "#0B6B37", okBg: "#D7F8E3", bad: "#B42323", badBg: "#FFE2E2", shadow: "0 12px 32px rgba(17,18,24,.16)" },
    dark: { surface: "#17171F", border: "#32323E", text: "#F5F5FA", muted: "#ACADBD", hover: "#292655", hoverText: "#FFFFFF", ok: "#5BE39A", okBg: "#123C29", bad: "#FF7F7F", badBg: "#4A171C", shadow: "0 12px 32px rgba(0,0,0,.5)" },
  };

  function vars(el) {
    const k = TOKENS[theme] || TOKENS.light;
    const v = {
      "--surface": k.surface, "--border": k.border, "--text": k.text, "--muted": k.muted, "--hover": k.hover, "--hover-text": k.hoverText,
      "--ok": k.ok, "--ok-bg": k.okBg, "--bad": k.bad, "--bad-bg": k.badBg, "--shadow": k.shadow, "color-scheme": theme,
    };
    for (const name in v) el.style.setProperty(name, v[name]);
  }

  // ------------------------------------------------------------ building blocks

  // A tag name the page can't know in advance (so no selector of its own
  // targets it, and it can't register an element of that name first).
  const TAG = "dp-" + Math.random().toString(36).slice(2, 10) + "-x";

  // Inside the shadow root, the browser's own button look is removed.
  const RESET =
    "*,*::before,*::after{box-sizing:border-box}" +
    "button{all:unset;box-sizing:border-box;cursor:pointer}" +
    "svg{display:block;fill:none}";

  // A host element and its closed shadow root. setHost() gives the element
  // its own look from inside the shadow root (":host" with !important), which
  // no style of the page can override.
  function shadowHost(css) {
    const host = document.createElement(TAG);
    const root = host.attachShadow({ mode: "closed" });
    let own;
    try {
      const base = new CSSStyleSheet();
      base.replaceSync(RESET + css);
      own = new CSSStyleSheet();
      root.adoptedStyleSheets = [base, own];
    } catch (e) {
      el("style", "", root).textContent = RESET + css;
      const st = el("style", "", root);
      own = { replaceSync: (text) => (st.textContent = text) };
    }
    let last = "";
    function setHost(props) {
      let text = ":host{all:initial!important;";
      for (const k in props) text += k + ":" + props[k] + "!important;";
      text += "}";
      if (text !== last) {
        last = text;
        own.replaceSync(text);
      }
    }
    return { host, root, setHost };
  }

  function el(tag, cls, parent) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (parent) parent.appendChild(e);
    return e;
  }

  // Icons are drawn with DOM calls from the SVG text in icons.js.
  const SVG_NS = "http://www.w3.org/2000/svg";
  function icon(name) {
    const src = (window.REICON && window.REICON[name]) || "";
    const re = /<(\/?)([a-zA-Z]+)((?:\s+[\w:-]+="[^"]*")*)\s*(\/?)>/g;
    const stack = [];
    let top = null;
    let m;
    while ((m = re.exec(src))) {
      const [, closing, tag, attrs, self] = m;
      if (closing) {
        stack.pop();
        continue;
      }
      const node = document.createElementNS(SVG_NS, tag);
      for (const a of attrs.matchAll(/([\w:-]+)="([^"]*)"/g)) if (a[1] !== "xmlns") node.setAttribute(a[1], a[2]);
      if (stack.length) stack[stack.length - 1].appendChild(node);
      else top = node;
      if (!self) stack.push(node);
    }
    return top || document.createElement("span");
  }

  // ------------------------------------------------------------ shield

  // host element -> { root, act(element), escape() }
  const ours = new Map();
  function owner(ev) {
    const path = ev.composedPath ? ev.composedPath() : [];
    for (const n of path) if (ours.has(n)) return n;
    return null;
  }
  const SHIELDED = ["pointerdown", "pointerup", "pointercancel", "mousedown", "mouseup", "click", "dblclick", "auxclick", "contextmenu",
    "touchstart", "touchmove", "touchend", "keydown", "keyup", "keypress", "focusin", "focusout"];
  for (const type of SHIELDED) {
    window.addEventListener(type, (ev) => {
      const host = owner(ev);
      if (!host) return;
      // Nothing else (the page included) sees what happens on our buttons.
      ev.stopImmediatePropagation();
      if (!ev.isTrusted) {
        ev.preventDefault();
        return;
      }
      const o = ours.get(host);
      if (type === "click") {
        // A click from the keyboard (Enter, Space) has no position.
        const target = ev.detail === 0 ? o.root.activeElement : o.root.elementFromPoint(ev.clientX, ev.clientY);
        const a = target && target.closest("[data-act]");
        if (a) {
          ev.preventDefault();
          o.act(a);
        }
      } else if (type === "keydown" && ev.key === "Escape" && o.escape) {
        o.escape();
      }
    }, true);
  }

  // ------------------------------------------------------------ toast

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

  const FLOATING = { position: "fixed", "z-index": "2147483647", margin: "0", padding: "0", border: "0", background: "transparent",
    width: "auto", height: "auto", right: "auto", bottom: "auto", overflow: "visible", "pointer-events": "auto", transform: "none",
    opacity: "1", visibility: "visible", "box-sizing": "border-box" };

  function toast(text, error) {
    const { host, root, setHost } = shadowHost(`
      .t{display:flex;align-items:center;gap:10px;max-width:380px;font:600 13.5px/1.4 ${FONT};padding:12px 16px 12px 12px;border-radius:16px;
         background:var(--surface);color:var(--text);border:1px solid var(--border);box-shadow:var(--shadow);animation:in .15s ease-out}
      .i{width:28px;height:28px;border-radius:9px;display:grid;place-items:center;flex:none;background:var(--ok-bg);color:var(--ok)}
      .t.e .i{background:var(--bad-bg);color:var(--bad)}
      .i svg{width:17px;height:17px}
      @keyframes in{from{opacity:0;transform:translateY(6px)}}
      @media (prefers-reduced-motion: reduce){.t{animation:none}}`);
    setHost({ ...FLOATING, display: "block", top: "auto", left: "auto", right: "20px", bottom: "20px" });
    const box = el("div", "t" + (error ? " e" : ""), root);
    box.setAttribute("role", "status");
    box.setAttribute("aria-live", "polite");
    vars(box);
    el("span", "i", box).appendChild(icon(error ? "alert-triangle" : "check-circle"));
    el("span", "m", box).textContent = text;
    ours.set(host, { root, act() {} });
    document.documentElement.appendChild(host);
    const keep = setInterval(() => {
      if (!host.isConnected) document.documentElement.appendChild(host);
    }, 500);
    setTimeout(() => {
      clearInterval(keep);
      ours.delete(host);
      host.remove();
    }, 4000);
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
    const { host, root, setHost } = shadowHost(`
      .w{position:relative;font:13px/1.4 ${FONT};color:var(--text)}
      .b{--f:0%;display:flex;align-items:center;gap:6px;font:600 13px/1 ${FONT};color:#fff;height:32px;padding:0 16px;
         background:#1B2FE0;border:1px solid rgba(255,255,255,.28);border-radius:999px;
         box-shadow:0 4px 14px rgba(0,0,0,.35);white-space:nowrap;transition:filter .15s}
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
      .m.open{display:block}
      .i{display:flex;align-items:center;gap:10px;color:var(--text);padding:10px 12px;border-radius:11px;width:100%;text-align:left;font:13px/1.4 ${FONT}}
      .i svg{width:18px;height:18px;color:var(--muted);flex:none}
      .i:hover,.i:focus-visible{background:var(--hover);color:var(--hover-text)}
      .i:hover svg{color:var(--hover-text)}
      .e{color:var(--muted);padding:10px 12px;line-height:1.45}
      .x{position:absolute;right:-7px;top:-7px;width:18px;height:18px;border-radius:50%;border:1px solid var(--border);
         background:var(--surface);color:var(--text);padding:3px;display:grid;place-items:center;box-shadow:var(--shadow);
         opacity:0;transition:opacity .15s}
      .w:hover .x,.x:focus-visible{opacity:1}
      .x svg{width:10px;height:10px}
      @media (prefers-reduced-motion: reduce){.b,.x{transition:none}}`);
    const me = { host, key: "", state: null, pos: { display: "none", top: "0px", left: "0px" } };
    me.pin = () => setHost({ ...FLOATING, "z-index": "2147483646", ...me.pos });
    me.pin();
    const wrap = el("div", "w", root);
    const btn = el("button", "b", wrap);
    btn.type = "button";
    btn.dataset.act = "main";
    btn.appendChild(icon("download2"));
    const lbl = el("span", "lbl", btn);
    const close = el("button", "x", wrap);
    close.type = "button";
    close.dataset.act = "hide";
    close.appendChild(icon("x"));
    const menu = el("div", "m", wrap);
    menu.setAttribute("role", "menu");
    const items = new WeakMap(); // menu row -> item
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
      vars(wrap);
      close.title = t("overlay.hide");
      close.setAttribute("aria-label", t("overlay.hide"));
      showState(me.state);
    }
    function openMenu(list) {
      menu.replaceChildren();
      if (!list.length) el("div", "e", menu).textContent = t("overlay.not_detected");
      for (const item of list) {
        const d = el("button", "i", menu);
        d.type = "button";
        d.dataset.act = "item";
        d.setAttribute("role", "menuitem");
        d.appendChild(icon(/^audio/.test(item.type) ? "music-note" : "video"));
        d.appendChild(document.createTextNode(label(item)));
        d.title = item.url;
        items.set(d, item);
      }
      menu.classList.add("open");
      const first = menu.querySelector(".i");
      if (first) first.focus();
    }
    function act(a) {
      if (a.dataset.act === "hide") {
        me.hidden = true;
        me.pos = { display: "none", top: "0px", left: "0px" };
        me.pin();
      } else if (a.dataset.act === "item") {
        menu.classList.remove("open");
        const item = items.get(a);
        if (item) send(item, me);
      } else if (menu.classList.contains("open")) {
        menu.classList.remove("open");
      } else {
        candidates(video, (list) => (list.length === 1 ? send(list[0], me) : openMenu(list)));
      }
    }
    me.apply = apply;
    me.showState = showState;
    me.setCompact = (on) => wrap.classList.toggle("c", on);
    me.width = () => wrap.getBoundingClientRect().width || 30;
    apply();
    ours.set(host, { root, act, escape: () => menu.classList.remove("open") });
    document.documentElement.appendChild(host);
    return me;
  }

  // ------------------------------------------------------------ YouTube: below the video

  let yt = null; // { host, apply, pin }

  function ytTarget() {
    return (
      document.querySelector("ytd-watch-metadata #top-level-buttons-computed") ||
      document.querySelector("#menu-container #top-level-buttons-computed") ||
      document.querySelector("ytd-video-primary-info-renderer #top-level-buttons-computed")
    );
  }

  function makeYtButton() {
    const { host, root, setHost } = shadowHost(`
      .b{--f:0%;position:relative;overflow:hidden;display:inline-flex;align-items:center;gap:6px;height:36px;padding:0 16px 0 12px;
         border-radius:18px;white-space:nowrap;font:500 14px/36px Roboto,Arial,sans-serif;
         color:var(--fg);background:var(--bg);font-variant-numeric:tabular-nums}
      .b:hover{background:var(--hov)}
      .b:focus-visible{outline:2px solid #3EA6FF;outline-offset:2px}
      .f{position:absolute;left:0;top:0;bottom:0;width:var(--f);background:var(--fill);transition:width .4s}
      .b[data-kind=done] .f{background:var(--ok-bg)}
      .b[data-kind=done]{color:var(--ok)}
      .b[data-kind=failed]{color:var(--bad)}
      img,.l{position:relative}
      img{display:block;width:20px;height:20px;border-radius:5px}
      @media (prefers-reduced-motion: reduce){.f{transition:none}}`);
    const pinYt = () => setHost({ display: "inline-flex", "align-items": "center", "margin-left": "8px", flex: "none", position: "relative",
      "vertical-align": "middle", "pointer-events": "auto", visibility: "visible", opacity: "1" });
    pinYt();
    const btn = el("button", "b", root);
    btn.type = "button";
    btn.dataset.act = "send";
    el("span", "f", btn);
    const img = el("img", "", btn);
    img.alt = "";
    img.src = chrome.runtime.getURL("icons/logo32.png");
    const l = el("span", "l", btn);
    function act() {
      const u = youtubeUrl();
      if (u) send({ url: u, type: "youtube", size: null }, null);
    }
    const PALETTE = {
      dark: { "--fg": "#f1f1f1", "--bg": "rgba(255,255,255,.1)", "--hov": "rgba(255,255,255,.2)", "--fill": "rgba(62,166,255,.32)", "--ok": "#5BE39A", "--ok-bg": "rgba(91,227,154,.18)", "--bad": "#FF7F7F" },
      light: { "--fg": "#0f0f0f", "--bg": "rgba(0,0,0,.05)", "--hov": "rgba(0,0,0,.1)", "--fill": "rgba(6,95,212,.2)", "--ok": "#0B6B37", "--ok-bg": "rgba(11,107,55,.14)", "--bad": "#B42323" },
    };
    function apply() {
      // YouTube marks its dark theme on <html dark>.
      const pal = PALETTE[document.documentElement.hasAttribute("dark") ? "dark" : "light"];
      for (const k in pal) btn.style.setProperty(k, pal[k]);
      const st = stateFor(keyOf(youtubeUrl() || ""));
      const frac = st && typeof st.frac === "number" ? st.frac : 0;
      btn.style.setProperty("--f", (frac * 100).toFixed(1) + "%");
      btn.dataset.kind = st ? st.kind : "";
      l.textContent = st ? stateText(st) : t("overlay.download");
      const tip = st ? stateTip(st) : t("menu.context");
      btn.title = tip;
      btn.setAttribute("aria-label", tip);
    }
    ours.set(host, { root, act });
    return { host, apply, pin: pinYt };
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
    yt.pin();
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
      if (!v.isConnected) {
        b.host.remove();
        ours.delete(b.host);
        buttons.delete(v);
        continue;
      }
      // The page removed it or moved it somewhere else: put it back.
      if (b.host.parentNode !== document.documentElement) document.documentElement.appendChild(b.host);
      const r = v.getBoundingClientRect();
      const direct = /^https?:/i.test(v.currentSrc || v.src || "");
      const fits = r.width >= 120 && r.height >= 68;
      // The button sits at the video's top corner: once that corner scrolls
      // away it would float over the page's header, so it hides instead.
      const onScreen = r.top >= -2 && r.top < innerHeight - 40 && r.right > 0 && r.left < innerWidth;
      const player = below && !!v.closest("#movie_player, ytd-player");
      const show = showButton && !player && !b.hidden && onScreen && (fits || v.tagName === "AUDIO") && (detected > 0 || direct || !!youtubeUrl());
      if (show) shown.push([v, b, r]);
      else {
        b.pos = { display: "none", top: "0px", left: "0px" };
        b.pin();
      }
    }
    // Many videos (a feed or a grid), or a small one: just an icon at the corner.
    const many = shown.filter(([v]) => v.tagName === "VIDEO").length >= MANY;
    for (const [v, b, r] of shown) {
      const compact = many || (v.tagName === "VIDEO" && (r.width < 360 || r.height < 200));
      b.setCompact(compact);
      b.pos = { display: "block", top: b.pos.top, left: b.pos.left };
      b.pin();
      const gap = compact ? 6 : 10;
      const w = b.width();
      b.pos.top = Math.max(4, r.top + gap) + "px";
      b.pos.left = Math.max(4, Math.min(innerWidth - w - 4, r.right - w - gap)) + "px";
      b.pin();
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
