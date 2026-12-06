// Downloader Pro - video detector (service worker).
// Watches what each tab downloads; responses that are video, audio or video
// playlists (HLS .m3u8) are remembered per tab and can be sent to the app,
// which listens only on this computer at 127.0.0.1:47321.
importScripts("i18n.js");
const I = self.DESC_I18N;

const APP = "http://127.0.0.1:47321";
const MEDIA_TYPE = /^(video\/|audio\/)/i;
const PLAYLIST_TYPE = /mpegurl/i;
const MEDIA_EXT = /\.(mp4|m4v|webm|mkv|mov|avi|flv|mp3|m4a|aac|ogg|oga|opus|wav|m3u8)(\?|#|$)/i;
// Pieces of a stream, not whole files: skip them.
const SEGMENT = /\.(ts|m4s)(\?|#|$)|[?&](range|bytes)=|\/range\/|init\.mp4/i;
const MIN_SIZE = 300 * 1024;
const MAX_PER_TAB = 30;

function header(list, name) {
  const h = (list || []).find((x) => x.name.toLowerCase() === name);
  return h ? h.value : "";
}

function totalSize(headers) {
  const range = header(headers, "content-range");
  if (range) {
    const t = parseInt(range.split("/").pop(), 10);
    if (t > 0) return t;
  }
  const len = parseInt(header(headers, "content-length") || "0", 10);
  return len > 0 ? len : null;
}

async function getList(tabId) {
  const key = "tab" + tabId;
  const got = await chrome.storage.session.get(key);
  return got[key] || [];
}

async function setList(tabId, list) {
  await chrome.storage.session.set({ ["tab" + tabId]: list });
  const n = list.length;
  chrome.action.setBadgeBackgroundColor({ tabId, color: "#253BFF" }).catch(() => {});
  chrome.action.setBadgeText({ tabId, text: n ? String(n) : "" }).catch(() => {});
  chrome.tabs.sendMessage(tabId, { type: "media-count", count: n }).catch(() => {});
}

async function remember(tabId, item) {
  const list = await getList(tabId);
  const i = list.findIndex((x) => x.url === item.url);
  if (i >= 0) list.splice(i, 1);
  list.unshift(item);
  await setList(tabId, list.slice(0, MAX_PER_TAB));
}

chrome.webRequest.onHeadersReceived.addListener(
  (d) => {
    if (d.tabId < 0 || d.url.startsWith(APP) || !/^https?:/i.test(d.url)) return;
    if (d.statusCode >= 400) return;
    const type = header(d.responseHeaders, "content-type").split(";")[0].trim().toLowerCase();
    const playlist = PLAYLIST_TYPE.test(type) || /\.m3u8(\?|#|$)/i.test(d.url);
    const media =
      MEDIA_TYPE.test(type) ||
      ((type === "application/octet-stream" || type === "binary/octet-stream") && MEDIA_EXT.test(d.url));
    if (!playlist && !media) return;
    if (!playlist && (type === "video/mp2t" || SEGMENT.test(d.url))) return;
    const size = totalSize(d.responseHeaders);
    if (!playlist && size !== null && size < MIN_SIZE) return;
    remember(d.tabId, {
      url: d.url,
      type: playlist ? "hls" : type || "video",
      size,
      time: Date.now(),
    });
  },
  { urls: ["<all_urls>"], types: ["media", "xmlhttprequest", "other", "object", "sub_frame"] },
  ["responseHeaders"]
);

// A new page in the tab: forget what the old one played.
chrome.tabs.onUpdated.addListener((tabId, info) => {
  if (info.status === "loading" && info.url) setList(tabId, []);
});
chrome.tabs.onRemoved.addListener((tabId) => chrome.storage.session.remove("tab" + tabId));

// Sends a link to the app. Returns { ok } or { ok: false, code, status }.
async function sendToApp(item) {
  let r;
  try {
    r = await fetch(APP + "/add", {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Descargador": "1" },
      body: JSON.stringify(item),
    });
  } catch (e) {
    return { ok: false, code: "closed" };
  }
  if (!r.ok) return { ok: false, code: "status", status: r.status };
  lastCheckIn = Date.now();
  return { ok: true };
}

// Asks whether the app is there. The X-Descargador mark tells the app this is
// the extension checking in (shown as "Browser connected" in the app). The
// app answers with its language and theme, kept for "Same as the app".
async function ping() {
  let r;
  try {
    r = await fetch(APP + "/ping", { headers: { "X-Descargador": "1" }, cache: "no-store" });
  } catch (e) {
    return { state: "unavailable" };
  }
  if (!r.ok) return { state: "disconnected" };
  let j = {};
  try {
    j = await r.json();
  } catch (e) {}
  if (j.app !== "Descargador" && j.ok !== true) return { state: "disconnected" };
  lastCheckIn = Date.now();
  const app = { appLang: j.lang || "", appTheme: j.theme || "", appVersion: j.version || "" };
  const old = await chrome.storage.local.get({ appLang: "", appTheme: "", appVersion: "" });
  if (old.appLang !== app.appLang || old.appTheme !== app.appTheme || old.appVersion !== app.appVersion) {
    await chrome.storage.local.set(app);
  }
  return { state: "connected", version: j.version || "" };
}

// How far the downloads have got, as the app reports it (GET /status, same
// mark as /add). Cached briefly: every tab with a tracked video and the popup
// ask about once a second.
let statusCache = { at: 0, data: null };
async function appStatus() {
  if (statusCache.data && Date.now() - statusCache.at < 800) return statusCache.data;
  let data = { ok: false, downloads: [] };
  try {
    const r = await fetch(APP + "/status", { headers: { "X-Descargador": "1" }, cache: "no-store" });
    if (r.ok) {
      const j = await r.json();
      data = { ok: true, downloads: Array.isArray(j.downloads) ? j.downloads : [] };
    }
  } catch (e) {}
  statusCache = { at: Date.now(), data };
  return data;
}

// Check in now and then while the browser is in use (at most once a minute).
let lastCheckIn = 0;
function checkIn() {
  if (Date.now() - lastCheckIn > 60 * 1000) {
    lastCheckIn = Date.now();
    ping();
  }
}
chrome.tabs.onActivated.addListener(checkIn);
chrome.tabs.onUpdated.addListener((tabId, info) => {
  if (info.status === "complete") checkIn();
});
chrome.runtime.onStartup.addListener(checkIn);

chrome.runtime.onMessage.addListener((msg, sender, reply) => {
  (async () => {
    const tabId = msg.tabId ?? (sender.tab ? sender.tab.id : -1);
    if (msg.type === "list") {
      reply({ ok: true, items: await getList(tabId) });
    } else if (msg.type === "ping") {
      reply(await ping());
    } else if (msg.type === "send") {
      statusCache.at = 0;
      reply(await sendToApp(msg.item));
    } else if (msg.type === "status") {
      reply(await appStatus());
    }
  })();
  return true;
});

// Right click on a link, video or audio: "Download with Downloader Pro".
async function menuTitle() {
  return I.translator(I.resolveLang(await I.prefs()))("menu.context");
}
async function makeMenu() {
  const title = await menuTitle();
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "descargador", title, contexts: ["link", "video", "audio"] });
  });
}
chrome.runtime.onInstalled.addListener((details) => {
  makeMenu();
  ping();
  // First install: show the welcome page with the connection status.
  if (details.reason === "install") chrome.tabs.create({ url: chrome.runtime.getURL("options.html?welcome=1") });
});
// The language may change in the settings or in the app.
chrome.storage.onChanged.addListener(async (changes) => {
  if (changes.lang || changes.appLang) {
    chrome.contextMenus.update("descargador", { title: await menuTitle() }, () => void chrome.runtime.lastError);
  }
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const url = info.srcUrl && /^https?:/i.test(info.srcUrl) ? info.srcUrl : info.linkUrl;
  if (!url) return;
  const r = await sendToApp({ url, title: "", page: info.pageUrl || "", type: info.mediaType || "link" });
  if (tab && tab.id >= 0) chrome.tabs.sendMessage(tab.id, { type: "toast", result: r }).catch(() => {});
});
