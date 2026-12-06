// Downloader Pro extension: texts in English and Spanish, and the language and
// theme choice. Loaded by the service worker, the content script, the popup
// and the options page.
//
// Language and theme can be "app" (follow the Downloader Pro app; it reports its
// choice when the extension checks in, and the last answer is kept in
// storage.local), or set here. Without an answer from the app, the browser's
// language and colour scheme are used.
(function (g) {
  "use strict";
  const PORT = 47321;

  const STRINGS = {
    en: {
      "app.subtitle": "Video detector",
      "state.connecting": "Connecting…",
      "state.connected": "Connected",
      "state.disconnected": "Disconnected",
      "state.unavailable": "App unavailable",
      "state.connected_tip": "Downloader Pro is open and ready to receive links.",
      "state.disconnected_tip": "Something other than Downloader Pro answered on port {port}.",
      "state.unavailable_tip": "Open Downloader Pro on this computer to send links.",
      "banner.unavailable_title": "Downloader Pro isn’t open",
      "banner.unavailable_body": "Open the app on this computer, then try again. Links can only be sent while it’s running.",
      "banner.disconnected_title": "Couldn’t reach Downloader Pro",
      "banner.disconnected_body": "Another program answered on the app’s local port ({port}). Close it or restart Downloader Pro.",
      "common.retry": "Try again",
      "popup.on_this_page": "On this page",
      "popup.empty_title": "No video or audio found yet",
      "popup.empty_body": "Play the video for a few seconds, then open this panel again.",
      "popup.download": "Download",
      "popup.download_named": "Download {name}",
      "popup.settings": "Settings",
      "popup.toggle_button": "Button over videos",
      "item.youtube": "YouTube video",
      "item.youtube_sub": "YouTube · choose the quality in Downloader Pro",
      "item.streaming": "Streaming (HLS)",
      "item.live_streaming": "Live or streaming video (HLS)",
      "item.size_unknown": "size unknown",
      "item.youtube_menu": "YouTube video (choose the quality in Downloader Pro)",
      "send.sent": "Sent to Downloader Pro",
      "send.closed": "Downloader Pro isn’t open. Open it and try again.",
      "send.status": "Downloader Pro answered with code {code}.",
      "send.extension": "Couldn’t talk to the extension. Reload the page and try again.",
      "send.failed": "Couldn’t send the link.",
      "overlay.download": "Download",
      "overlay.hide": "Hide",
      "overlay.not_detected": "The file hasn’t been detected yet. Play the video for a few seconds and click again.",
      "menu.context": "Download with Downloader Pro",
      "options.title": "Downloader Pro settings",
      "options.welcome_title": "Welcome to Downloader Pro",
      "options.welcome_body": "The extension finds videos and audio on the pages you visit and sends them to the Downloader Pro app with one click.",
      "options.connection": "Connection",
      "options.connection_body": "The extension only talks to the app on this computer (127.0.0.1:{port}).",
      "options.check_again": "Check again",
      "options.version": "App version {version}",
      "options.appearance": "Language and appearance",
      "options.language": "Language",
      "options.theme": "Theme",
      "options.follow_app": "Same as the app",
      "options.follow_hint": "“Same as the app” follows the language and theme chosen in Downloader Pro.",
      "options.system": "System",
      "options.light": "Light",
      "options.dark": "Dark",
      "options.pages": "On web pages",
      "options.show_button": "Show a download button over videos",
      "options.show_button_hint": "You can also right-click a link or video and choose “Download with Downloader Pro”.",
      "options.how": "How to use it",
      "options.how1": "Play a video: a “Download” button appears over it (on YouTube, below the video next to Like and Share). When there are many videos, each one gets a small download icon at its corner.",
      "options.how2": "Or click the extension icon to see everything detected in the tab.",
      "options.how3": "YouTube videos open in Downloader Pro, where you choose the quality.",
      "options.limits": "Protected videos (encrypted or with DRM, such as Netflix) can’t be downloaded.",
      "options.saved": "Saved",
      "progress.sending": "Sending…",
      "progress.waiting": "In Downloader Pro",
      "progress.waiting_tip": "Sent: choose the folder (or the quality) in the Downloader Pro window.",
      "progress.running": "Downloading…",
      "progress.queued": "Queued",
      "progress.paused": "Paused",
      "progress.done": "Downloaded",
      "progress.failed": "Failed",
      "progress.tip": "{name}: {pct}",
      "dl.title": "Downloads",
      "dl.connecting": "Connecting…",
      "dl.queued": "Queued",
      "dl.paused": "Paused",
      "dl.complete": "Finished",
      "dl.error": "Couldn’t finish",
      "dl.of": "{done} of {total}",
      "options.youtube": "On YouTube",
      "options.yt_place": "Download button",
      "options.yt_below": "Below the video, next to Like and Share",
      "options.yt_over": "Over the video",
      "options.show_progress": "Show the download progress on the button",
      "options.show_progress_hint": "After you send a video, its button shows how far the download has got (for example 45 %) and “Downloaded” when it finishes. The extension’s panel lists every download in progress.",
    },
    es: {
      "app.subtitle": "Detector de vídeos",
      "state.connecting": "Conectando…",
      "state.connected": "Conectado",
      "state.disconnected": "Desconectado",
      "state.unavailable": "App no disponible",
      "state.connected_tip": "Downloader Pro está abierto y listo para recibir enlaces.",
      "state.disconnected_tip": "Un programa distinto de Downloader Pro respondió en el puerto {port}.",
      "state.unavailable_tip": "Abre Downloader Pro en este equipo para enviar enlaces.",
      "banner.unavailable_title": "Downloader Pro no está abierto",
      "banner.unavailable_body": "Abre la aplicación en este equipo y vuelve a intentarlo. Solo se pueden enviar enlaces mientras está abierta.",
      "banner.disconnected_title": "No se pudo conectar con Downloader Pro",
      "banner.disconnected_body": "Otro programa respondió en el puerto local de la aplicación ({port}). Ciérralo o reinicia Downloader Pro.",
      "common.retry": "Reintentar",
      "popup.on_this_page": "En esta página",
      "popup.empty_title": "Aún no se ha detectado ningún vídeo ni audio",
      "popup.empty_body": "Reproduce el vídeo unos segundos y vuelve a abrir este panel.",
      "popup.download": "Descargar",
      "popup.download_named": "Descargar {name}",
      "popup.settings": "Configuración",
      "popup.toggle_button": "Botón sobre los vídeos",
      "item.youtube": "Vídeo de YouTube",
      "item.youtube_sub": "YouTube · eliges la calidad en Downloader Pro",
      "item.streaming": "Streaming (HLS)",
      "item.live_streaming": "Vídeo en directo o por streaming (HLS)",
      "item.size_unknown": "tamaño desconocido",
      "item.youtube_menu": "Vídeo de YouTube (eliges la calidad en Downloader Pro)",
      "send.sent": "Enviado a Downloader Pro",
      "send.closed": "Downloader Pro no está abierto. Ábrelo y vuelve a intentarlo.",
      "send.status": "Downloader Pro respondió con el código {code}.",
      "send.extension": "No se pudo hablar con la extensión. Recarga la página y vuelve a intentarlo.",
      "send.failed": "No se pudo enviar el enlace.",
      "overlay.download": "Descargar",
      "overlay.hide": "Ocultar",
      "overlay.not_detected": "Aún no se ha detectado el archivo. Reproduce el vídeo unos segundos y vuelve a pulsar.",
      "menu.context": "Descargar con Downloader Pro",
      "options.title": "Configuración de Downloader Pro",
      "options.welcome_title": "Te damos la bienvenida a Downloader Pro",
      "options.welcome_body": "La extensión encuentra los vídeos y audios de las páginas que visitas y los envía a la aplicación Downloader Pro con un clic.",
      "options.connection": "Conexión",
      "options.connection_body": "La extensión solo se comunica con la aplicación de este equipo (127.0.0.1:{port}).",
      "options.check_again": "Comprobar de nuevo",
      "options.version": "Versión de la aplicación: {version}",
      "options.appearance": "Idioma y apariencia",
      "options.language": "Idioma",
      "options.theme": "Tema",
      "options.follow_app": "Igual que la aplicación",
      "options.follow_hint": "«Igual que la aplicación» sigue el idioma y el tema elegidos en Downloader Pro.",
      "options.system": "Sistema",
      "options.light": "Claro",
      "options.dark": "Oscuro",
      "options.pages": "En las páginas web",
      "options.show_button": "Mostrar un botón de descarga sobre los vídeos",
      "options.show_button_hint": "También puedes hacer clic derecho en un enlace o vídeo y elegir «Descargar con Downloader Pro».",
      "options.how": "Cómo se usa",
      "options.how1": "Reproduce un vídeo: encima aparece el botón «Descargar» (en YouTube, debajo del vídeo junto a Me gusta y Compartir). Si hay muchos vídeos, cada uno tiene un pequeño icono de descarga en su esquina.",
      "options.how2": "O pulsa el icono de la extensión para ver todo lo detectado en la pestaña.",
      "options.how3": "Los vídeos de YouTube se abren en Downloader Pro, donde eliges la calidad.",
      "options.limits": "Los vídeos protegidos (cifrados o con DRM, como Netflix) no se pueden descargar.",
      "options.saved": "Guardado",
      "progress.sending": "Enviando…",
      "progress.waiting": "En Downloader Pro",
      "progress.waiting_tip": "Enviado: elige la carpeta (o la calidad) en la ventana de Downloader Pro.",
      "progress.running": "Descargando…",
      "progress.queued": "En cola",
      "progress.paused": "En pausa",
      "progress.done": "Descargado",
      "progress.failed": "Falló",
      "progress.tip": "{name}: {pct}",
      "dl.title": "Descargas",
      "dl.connecting": "Conectando…",
      "dl.queued": "En cola",
      "dl.paused": "En pausa",
      "dl.complete": "Terminada",
      "dl.error": "No pudo terminar",
      "dl.of": "{done} de {total}",
      "options.youtube": "En YouTube",
      "options.yt_place": "Botón de descarga",
      "options.yt_below": "Debajo del vídeo, junto a Me gusta y Compartir",
      "options.yt_over": "Encima del vídeo",
      "options.show_progress": "Mostrar el progreso de la descarga en el botón",
      "options.show_progress_hint": "Después de enviar un vídeo, su botón muestra por dónde va la descarga (por ejemplo 45 %) y «Descargado» al terminar. El panel de la extensión enumera todas las descargas en curso.",
    },
  };

  // ytPlace: on YouTube's watch page, "below" (next to Like and Share) or "over" the video.
  const DEFAULTS = { lang: "app", theme: "app", showButton: true, ytPlace: "below", showProgress: true };
  const APP_DEFAULTS = { appLang: "", appTheme: "", appVersion: "" };

  function browserLang() {
    try {
      return (chrome.i18n.getUILanguage() || "en").toLowerCase().startsWith("es") ? "es" : "en";
    } catch (e) {
      return "en";
    }
  }

  /** Everything that decides language and theme, from storage. */
  async function prefs() {
    const [s, l] = await Promise.all([chrome.storage.sync.get(DEFAULTS), chrome.storage.local.get(APP_DEFAULTS)]);
    return Object.assign({}, s, l);
  }

  function resolveLang(p) {
    const v = p.lang === "app" ? p.appLang : p.lang;
    return v === "es" || v === "en" ? v : browserLang();
  }

  function systemDark() {
    return !!(g.matchMedia && g.matchMedia("(prefers-color-scheme: dark)").matches);
  }

  function resolveTheme(p) {
    const v = p.theme === "app" ? p.appTheme : p.theme;
    if (v === "light" || v === "dark") return v;
    return systemDark() ? "dark" : "light";
  }

  /** A translate function for `lang`: t("key", { name: value }). */
  function translator(lang) {
    const table = STRINGS[lang] || STRINGS.en;
    return function t(key, vars) {
      let s = table[key] !== undefined ? table[key] : STRINGS.en[key] !== undefined ? STRINGS.en[key] : key;
      const all = Object.assign({ port: PORT }, vars || {});
      for (const k in all) s = s.split("{" + k + "}").join(String(all[k]));
      return s;
    };
  }

  function fmtSize(lang, b) {
    if (!b) return "";
    const nf = (v, d) => new Intl.NumberFormat(lang, { minimumFractionDigits: d, maximumFractionDigits: d }).format(v);
    if (b < 1024 * 1024) return nf(b / 1024, 0) + " KB";
    if (b < 1024 * 1024 * 1024) return nf(b / 1024 / 1024, 1) + " MB";
    return nf(b / 1024 / 1024 / 1024, 2) + " GB";
  }

  /** Extension pages: fills [data-i18n], [data-i18n-title], [data-i18n-aria]. */
  function localizePage(t, lang, theme) {
    const doc = g.document;
    doc.documentElement.lang = lang;
    doc.documentElement.dataset.theme = theme;
    for (const e of doc.querySelectorAll("[data-i18n]")) e.textContent = t(e.dataset.i18n);
    for (const e of doc.querySelectorAll("[data-i18n-title]")) e.title = t(e.dataset.i18nTitle);
    for (const e of doc.querySelectorAll("[data-i18n-aria]")) e.setAttribute("aria-label", t(e.dataset.i18nAria));
    try {
      g.localStorage.setItem("descargador-theme", theme);
    } catch (e) {}
  }

  // Extension pages only: apply the last theme before anything is drawn, so
  // the popup never flashes the wrong colours. (Never touches web pages.)
  try {
    if (g.document && g.location && /-extension:$/.test(g.location.protocol)) {
      const last = g.localStorage.getItem("descargador-theme");
      if (last === "light" || last === "dark") g.document.documentElement.dataset.theme = last;
    }
  } catch (e) {}

  g.DESC_I18N = { PORT, STRINGS, DEFAULTS, prefs, resolveLang, resolveTheme, translator, fmtSize, localizePage, browserLang };
})(typeof self !== "undefined" ? self : window);
