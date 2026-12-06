// Downloader Pro - shows a "Download" button over videos on the page (a small
// download icon at the corner when there are many videos or the video is small).
// Everything is drawn inside closed shadow roots so pages can't restyle it.
(() => {
  if (window.__descargadorLoaded) return;
  window.__descargadorLoaded = true;
  const I = window.DESC_I18N;

  let detected = 0;
  let showButton = true;
  let lang = "en";
  let theme = "light";
  let t = I.translator(lang);
  const buttons = new Map(); // video element -> { host, apply, setCompact }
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
    root.innerHTML = `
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
      <div class="t${error ? " e" : ""}" role="status" aria-live="polite" style="${vars()}"><span class="i"></span><span class="m"></span></div>`;
    root.querySelector(".i").innerHTML = ic(error ? "alert-triangle" : "check-circle");
    root.querySelector(".m").textContent = text;
    document.documentElement.appendChild(host);
    setTimeout(() => host.remove(), 4000);
  }

  function send(item) {
    let title = document.title || "";
    if (item.type === "youtube") {
      const h = document.querySelector("h1.ytd-watch-metadata, h1.title, #title h1");
      if (h && h.textContent.trim()) title = h.textContent.trim();
    }
    const full = { url: item.url, type: item.type, size: item.size, title, page: location.href };
    chrome.runtime.sendMessage({ type: "send", item: full }, (r) => {
      if (chrome.runtime.lastError) return toast(t("send.extension"), true);
      toast(resultText(r), !(r && r.ok));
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

  function makeButton(video) {
    const host = document.createElement("div");
    host.style.cssText = "position:fixed;z-index:2147483646;top:0;left:0;display:none";
    const root = host.attachShadow({ mode: "closed" });
    root.innerHTML = `
      <style>
        .w{position:relative;font:13px/1.4 ${FONT}}
        .b{display:flex;align-items:center;gap:6px;font:600 13px ${FONT};color:#fff;height:32px;padding:0 16px;
           background:#1B2FE0;border:1px solid rgba(255,255,255,.28);border-radius:999px;
           cursor:pointer;box-shadow:0 4px 14px rgba(0,0,0,.35);white-space:nowrap;transition:filter .15s}
        .b:hover{filter:brightness(1.15)}
        .b:focus-visible,.i:focus-visible,.x:focus-visible{outline:2px solid #8C9BFF;outline-offset:2px}
        .b svg{width:17px;height:17px;flex:none;display:none}
        .w.c .b{width:30px;height:30px;padding:0;justify-content:center}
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
      </div>`;
    root.querySelector(".b .ic").outerHTML = ic("download2");
    root.querySelector(".x").innerHTML = ic("x");
    const wrap = root.querySelector(".w");
    const btn = root.querySelector(".b");
    const close = root.querySelector(".x");
    const menu = root.querySelector(".m");
    function apply() {
      wrap.style.cssText = vars();
      root.querySelector(".lbl").textContent = t("overlay.download");
      btn.title = t("overlay.download");
      btn.setAttribute("aria-label", t("overlay.download"));
      close.title = t("overlay.hide");
      close.setAttribute("aria-label", t("overlay.hide"));
    }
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
          send(list[0]);
          return;
        }
        menu.innerHTML = "";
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
          span.innerHTML = ic(/^audio/.test(item.type) ? "music-note" : "video");
          if (span.firstChild) d.appendChild(span.firstChild);
          d.appendChild(document.createTextNode(label(item)));
          d.title = item.url;
          d.addEventListener("click", (ev) => {
            ev.stopPropagation();
            menu.style.display = "none";
            send(item);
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
    function setCompact(on) {
      wrap.classList.toggle("c", on);
    }
    return { host, apply, setCompact };
  }

  function place() {
    for (const v of document.querySelectorAll("video, audio")) {
      if (!buttons.has(v)) buttons.set(v, makeButton(v));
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
      const onScreen = r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth;
      const show = showButton && host.dataset.hidden !== "1" && onScreen && (fits || v.tagName === "AUDIO") && (detected > 0 || direct || !!youtubeUrl());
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

  // Language, theme and the "button over videos" switch.
  async function loadPrefs() {
    const p = await I.prefs();
    lang = I.resolveLang(p);
    theme = I.resolveTheme(p);
    t = I.translator(lang);
    showButton = p.showButton !== false;
    for (const b of buttons.values()) b.apply();
    place();
  }

  chrome.runtime.onMessage.addListener((msg) => {
    if (msg.type === "media-count") {
      detected = msg.count;
      place();
    } else if (msg.type === "toast") {
      toast(resultText(msg.result), !(msg.result && msg.result.ok));
    }
  });

  chrome.runtime.sendMessage({ type: "list" }, (r) => {
    if (!chrome.runtime.lastError && r && r.items) detected = r.items.length;
  });
  chrome.storage.onChanged.addListener(() => loadPrefs());
  if (window.matchMedia) window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => loadPrefs());
  loadPrefs();
  addEventListener("scroll", place, { passive: true, capture: true });
  addEventListener("resize", place);
  setInterval(place, 1000);
  place();
})();
