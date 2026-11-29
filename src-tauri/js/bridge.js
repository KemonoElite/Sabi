// Runs at the start of every Facebook page. This is glue only: it forwards
// events to Rust and shows what Rust sends back. Decisions, settings,
// translations and the settings screen's HTML all live in Rust (src/).
//
// It stays JavaScript because it has to run inside Facebook's page.
(() => {
  if (window.__sabi) return;
  const host = location.hostname;
  const ours = /(^|\.)(facebook|messenger)\.com$/i.test(host) && !/^(l|lm)\./i.test(host);
  const T = window.__TAURI_INTERNALS__;
  if (!ours || !T) return;

  const invoke = (cmd, args) => T.invoke(cmd, args || {});
  const quiet = (p) => p.catch(() => {});

  // A shadow root keeps Facebook's CSS out of Sabi's own UI.
  const mount = (id, css) => {
    const el = document.createElement("div");
    el.id = id;
    el.style.cssText = "all:initial;" + css;
    const root = el.attachShadow({ mode: "closed" });
    (document.body || document.documentElement).appendChild(el);
    return { el, root };
  };

  // ---- Toasts: Rust sends the already-translated text ----
  let toastBox = null;
  let toastTimer;
  const toast = (text) => {
    if (!toastBox || !toastBox.el.isConnected) {
      toastBox = mount(
        "__sabi_toast",
        "position:fixed;left:50%;bottom:72px;transform:translateX(-50%);z-index:2147483647;pointer-events:none;"
      );
      toastBox.root.innerHTML =
        "<style>div{font:14px/1.4 system-ui,sans-serif;color:#fff;background:rgba(40,40,40,.92);" +
        "padding:10px 18px;border-radius:20px;max-width:80vw;text-align:center;opacity:0;" +
        "transition:opacity .2s}div.on{opacity:1}</style><div></div>";
    }
    const box = toastBox.root.querySelector("div");
    box.textContent = String(text);
    box.classList.add("on");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => box.classList.remove("on"), 2200);
  };

  // ---- Settings screen: Rust renders it, this mounts it ----
  let screen = null;
  const hide = () => {
    if (screen) screen.el.remove();
    screen = null;
  };
  const show = (html) => {
    if (!html) return hide();
    if (!screen) {
      screen = mount("__sabi_settings", "");
      screen.root.addEventListener("click", (e) => {
        const el = e.target.closest("[data-event]");
        if (!el || (el.dataset.self && e.target !== el)) return;
        const event = { type: el.dataset.event };
        if (el.dataset.key) event.key = el.dataset.key;
        quiet(invoke("settings_event", { event }).then(show));
      });
    }
    screen.root.innerHTML = html;
  };

  // ---- The bridges the page scripts (scripts/*.js) call ----
  const bridges = {
    SettingsBridge: {
      onSettingsToggle: () => quiet(invoke("settings_open").then(show)),
    },
    ThemeBridge: {
      onThemeColorChanged: (color) => {
        if (color && color !== "null") quiet(invoke("theme_color", { color: String(color) }));
      },
    },
    DownloadBridge: {
      // `about` ({ author, title }) is optional; Rust builds the file name.
      downloadBase64File: (data, mime, about) => {
        const info = {
          author: String((about && about.author) || ""),
          title: String((about && about.title) || ""),
          pageTitle: document.title || "",
          tzOffsetMin: new Date().getTimezoneOffset(),
        };
        quiet(invoke("save_media", { data: String(data), mime: String(mime || ""), info }));
      },
    },
    ClipboardBridge: {
      copyImageToClipboard: (data) => quiet(invoke("copy_image", { data: String(data) })),
    },
  };
  for (const [name, obj] of Object.entries(bridges)) {
    Object.defineProperty(window, name, { value: Object.freeze(obj), writable: false, configurable: false });
  }

  // ---- Back button: Rust decides, the page carries it out ----
  const act = (a) => {
    if (!a) return;
    if (a.do === "render") show(a.html);
    else if (a.do === "close_settings") hide();
    else if (a.do === "go_back") history.back();
  };
  const onBack = async (payload) => {
    const canGoBack = !!(payload && payload.canGoBack);
    try {
      let a = await invoke("back_pressed");
      if (a && a.do === "ask_page") {
        // backHandlerNB() is defined by scripts/scripts.js; it closes
        // Facebook's own dialogs or scrolls the feed to the top.
        let result = "false";
        try {
          if (typeof window.backHandlerNB === "function") result = String(window.backHandlerNB());
        } catch (_) {}
        a = await invoke("back_page_result", { result, canGoBack });
      }
      act(a);
    } catch (_) {
      if (canGoBack) history.back();
    }
  };

  // Listen for the Android back button through Tauri's app plugin. A Tauri
  // "channel" is an id that native code can call back into.
  let channelId = null;
  const listen = () => {
    if (channelId !== null) return;
    const id = T.transformCallback((msg) => {
      if (msg && typeof msg === "object" && "end" in msg) return;
      onBack(msg && typeof msg === "object" && "message" in msg ? msg.message : msg);
    });
    const ipc = () => `__CHANNEL__:${id}`;
    channelId = id;
    invoke("plugin:app|register_listener", {
      event: "back-button",
      handler: { id, __TAURI_TO_IPC_KEY__: ipc, toJSON: ipc },
    }).catch(() => (channelId = null));
  };
  // Unregister when leaving, so a page without this script (an error page)
  // still gets the normal back behaviour.
  const unlisten = () => {
    if (channelId === null) return;
    quiet(invoke("plugin:app|remove_listener", { event: "back-button", channelId }));
    channelId = null;
  };
  addEventListener("pagehide", unlisten);
  addEventListener("pageshow", (e) => e.persisted && listen());
  listen();

  // Rust calls toast(); nothing else is exposed.
  window.__sabi = Object.freeze({ toast });
})();
