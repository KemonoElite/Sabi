// Runs at the start of every Facebook page, before Facebook's own scripts.
//
// The original app exposed four Kotlin objects to the page with
// addJavascriptInterface (SettingsBridge, ThemeBridge, DownloadBridge,
// ClipboardBridge). The injected scripts in `scripts/` still call those
// names, so they are recreated here on top of Tauri's IPC and the work is
// done in Rust. This file also handles the Android back button.
(() => {
  if (window.__sabi) return;
  const host = location.hostname;
  const ours = /(^|\.)(facebook|messenger)\.com$/i.test(host) && !/^(l|lm)\./i.test(host);
  const T = window.__TAURI_INTERNALS__;
  if (!ours || !T) return;

  const invoke = (cmd, args) => T.invoke(cmd, args || {});

  // ---- Translations (generated from the original strings.xml files) ----
  const ALL = window.__SABI_STRINGS__ || { en: {} };
  delete window.__SABI_STRINGS__;
  const pickLang = () => {
    const wanted = [...(navigator.languages || []), navigator.language || "en"];
    for (const tag of wanted) {
      const t = String(tag).toLowerCase();
      if (t.startsWith("zh") && /tw|hk|mo|hant/.test(t) && ALL["zh-TW"]) return ALL["zh-TW"];
      const base = t.split("-")[0];
      if (ALL[base]) return ALL[base];
    }
    return ALL.en;
  };
  const LANG = pickLang();
  const t = (key) => LANG[key] || ALL.en[key] || key;
  const isKey = (k) => typeof k === "string" && k in ALL.en;

  // ---- Toast (replaces Android's Toast) ----
  let toastTimer;
  const toast = (key) => {
    let hostEl = document.getElementById("__sabi_toast");
    if (!hostEl) {
      hostEl = document.createElement("div");
      hostEl.id = "__sabi_toast";
      hostEl.style.cssText =
        "all:initial;position:fixed;left:50%;bottom:72px;transform:translateX(-50%);" +
        "z-index:2147483647;pointer-events:none;";
      const root = hostEl.attachShadow({ mode: "open" });
      root.innerHTML =
        '<style>div{font:14px/1.4 system-ui,sans-serif;color:#fff;background:rgba(40,40,40,.92);' +
        "padding:10px 18px;border-radius:20px;max-width:80vw;text-align:center;opacity:0;" +
        "transition:opacity .2s}div.on{opacity:1}</style><div></div>";
      (document.body || document.documentElement).appendChild(hostEl);
    }
    const box = hostEl.shadowRoot.querySelector("div");
    box.textContent = t(key);
    box.classList.add("on");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => box.classList.remove("on"), 2200);
  };

  const report = (promise, fallback) =>
    promise.then(
      (key) => toast(isKey(key) ? key : fallback),
      (key) => toast(isKey(key) ? key : fallback)
    );

  // ---- The four bridges the scripts expect ----
  const bridges = {
    SettingsBridge: {
      onSettingsToggle: () => window.__sabi.openSettings(),
    },
    ThemeBridge: {
      onThemeColorChanged: (color) => {
        if (color && color !== "null") invoke("theme_color", { color: String(color) }).catch(() => {});
      },
    },
    DownloadBridge: {
      downloadBase64File: (data, mime) =>
        report(invoke("save_media", { data: String(data), mime: String(mime || "") }), "failed_to_save_file"),
    },
    ClipboardBridge: {
      copyImageToClipboard: (data) =>
        report(invoke("copy_image", { data: String(data) }), "failed_to_copy_image"),
    },
  };
  for (const [name, obj] of Object.entries(bridges)) {
    Object.defineProperty(window, name, { value: Object.freeze(obj), writable: false, configurable: false });
  }

  // ---- Back button ----
  // Same behaviour as NobookWV.kt: close the settings screen, else let
  // `backHandlerNB()` (scripts.js) close dialogs or scroll the feed to the
  // top; a second press while scrolling exits.
  let exitArmed = false;
  const exitApp = () => invoke("exit_app").catch(() => {});
  const onBack = (payload) => {
    if (window.__sabi.closeSettings()) return;
    if (exitArmed) return exitApp();
    let result = "false";
    try {
      if (typeof window.backHandlerNB === "function") result = String(window.backHandlerNB());
    } catch (_) {}
    if (result === "exit") return exitApp();
    if (result === "scrolling") {
      exitArmed = true;
      setTimeout(() => (exitArmed = false), 800);
      return;
    }
    if (payload && payload.canGoBack) history.back();
    else exitApp();
  };

  // A minimal Tauri Channel: an id the native side can call back into.
  let channelId = null;
  const listen = () => {
    if (channelId !== null) return;
    const id = T.transformCallback((msg) => {
      if (msg && typeof msg === "object" && "end" in msg) return;
      onBack(msg && typeof msg === "object" && "message" in msg ? msg.message : msg);
    });
    const channel = {
      id,
      __TAURI_TO_IPC_KEY__: () => `__CHANNEL__:${id}`,
      toJSON: () => `__CHANNEL__:${id}`,
    };
    channelId = id;
    invoke("plugin:app|register_listener", { event: "back-button", handler: channel }).catch(() => {
      channelId = null;
    });
  };
  // Unregister when leaving, so a page without this script (an error page)
  // still gets the normal back behaviour.
  const unlisten = () => {
    if (channelId === null) return;
    invoke("plugin:app|remove_listener", { event: "back-button", channelId }).catch(() => {});
    channelId = null;
  };
  addEventListener("pagehide", unlisten);
  addEventListener("pageshow", (e) => e.persisted && listen());
  listen();

  window.__sabi = {
    invoke,
    t,
    toast,
    // Replaced by settings_ui.js.
    openSettings: () => {},
    closeSettings: () => false,
  };
})();
