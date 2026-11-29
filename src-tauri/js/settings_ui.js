// The "Sabi settings" screen, drawn over Facebook inside a closed shadow
// root so Facebook's CSS can't reach it. Replaces SettingsDialog.kt,
// SettingsContent.kt and SettingsItem.kt. Settings are stored by Rust.
(() => {
  const nb = window.__sabi;
  if (!nb || nb.settingsUi) return;
  nb.settingsUi = true;
  const { invoke, t } = nb;

  // Material icon paths (Apache 2.0).
  const ICON = {
    back: "M17.77 3.77 16 2 6 12l10 10 1.77-1.77L9.54 12z",
    shield: "M12 1 3 5v6c0 5.55 3.84 10.74 9 12 5.16-1.26 9-6.45 9-12V5l-9-4zm7 10c0 4.52-2.98 8.69-7 9.93-4.02-1.24-7-5.41-7-9.93V6.3l7-3.11 7 3.11V11z",
    download: "M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z",
    copy: "M16 1H4c-1.1 0-2 .9-2 2v14h2V3h12V1zm3 4H8c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h11c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm0 16H8V7h11v14z",
    grid: "M3 3v8h8V3H3zm6 6H5V5h4v4zm-6 4v8h8v-8H3zm6 6H5v-4h4v4zm4-16v8h8V3h-8zm6 6h-4V5h4v4zm-6 4v8h8v-8h-8zm6 6h-4v-4h4v4z",
    zoom: "M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14zm.5-7H9v2H7v1h2v2h1v-2h2V9h-2z",
    desktop: "M21 2H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h7v2H8v2h8v-2h-2v-2h7c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm0 14H3V4h18v12z",
    fullscreen: "M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z",
    navbar: "M8 11h3v10h2V11h3l-4-4-4 4zM4 3v2h16V3H4z",
    circle: "M12 2C6.47 2 2 6.47 2 12s4.47 10 10 10 10-4.47 10-10S17.53 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8z",
    bolt: "M11 21h-1l1-7H7.5c-.88 0-.33-.75-.31-.78C8.48 10.94 10.42 7.54 13.01 3h1l-1 7h3.51c.4 0 .62.19.4.66C12.97 17.55 11 21 11 21z",
    check: "M9 16.17 4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z",
  };
  const svg = (d) => `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${d}"/></svg>`;

  const MAIN = [
    [
      { key: "remove_ads", icon: "shield", title: "remove_ads_title", sub: "hide_sponsored_ads_from_your_feed" },
      { key: "download_content", icon: "download", title: "download_content_title", sub: "enable_download_button_on_media_view" },
      { key: "copy_to_clipboard", icon: "copy", title: "copy_to_clipboard_title", sub: "enable_copy_to_clipboard_button_on_media_view" },
      { feed: true, icon: "grid", title: "customize_feed_title", sub: "customize_feed" },
    ],
    [
      { key: "pinch_to_zoom", icon: "zoom", title: "pinch_to_zoom_title", sub: "use_two_fingers_to_zoom_in_or_out" },
      { key: "desktop_layout", icon: "desktop", title: "desktop_layout_title", sub: "force_desktop_layout_may_not_be_suitable_for_smaller_display" },
      { key: "immersive_mode", icon: "fullscreen", title: "immersive_mode_title", sub: "hide_system_bars_for_a_fullscreen_experience" },
      { key: "sticky_navbar", icon: "navbar", title: "sticky_navbar_title", sub: "keep_the_navigation_bar_visible_while_scrolling" },
      { key: "amoled_black", icon: "circle", title: "amoled_black_title", sub: "enable_pure_black_theme_for_amoled_displays" },
    ],
  ];
  const FEED = [
    { key: "hide_suggested", title: "suggested_posts" },
    { key: "hide_reels", title: "reels" },
    { key: "hide_stories", title: "stories" },
    // Only in the mobile layout, as in the original.
    { key: "hide_people_you_may_know", title: "people_you_may_know", mobileOnly: true },
    { key: "hide_groups", title: "groups", mobileOnly: true },
  ];

  const CSS = `
    :host { all: initial; }
    * { box-sizing: border-box; }
    .screen { position: fixed; inset: 0; z-index: 2147483646; display: flex; flex-direction: column;
      font: 15px/1.35 system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
      background: var(--bg); color: var(--fg); -webkit-tap-highlight-color: transparent; }
    .light { --bg:#f2f3f5; --card:#fff; --fg:#1c1e21; --sub:#65676b; --line:#e4e6eb; --off:#bcc0c4; }
    .dark  { --bg:#18191a; --card:#242526; --fg:#e4e6eb; --sub:#b0b3b8; --line:#3a3b3c; --off:#4e4f50; }
    header { display: flex; align-items: center; justify-content: center; position: relative;
      padding: 12px 16px; padding-top: max(12px, env(safe-area-inset-top)); background: var(--card); }
    header h1 { margin: 0; font-size: 19px; font-weight: 700; }
    header button { position: absolute; left: 8px; }
    button { all: unset; cursor: pointer; display: flex; align-items: center; justify-content: center; }
    .icon-btn { width: 40px; height: 40px; border-radius: 50%; }
    svg { width: 24px; height: 24px; fill: currentColor; flex: none; }
    main { flex: 1; overflow-y: auto; padding: 16px; padding-bottom: 96px; }
    .group { background: var(--card); border-radius: 16px; overflow: hidden; margin-bottom: 12px; }
    .row { display: flex; align-items: center; gap: 16px; padding: 14px 16px; width: 100%; text-align: left; }
    .row + .row { border-top: 1px solid var(--line); }
    .row[aria-disabled="true"] { opacity: .5; }
    .row .txt { flex: 1; min-width: 0; }
    .row .title { font-size: 16px; font-weight: 600; }
    .row .sub { color: var(--sub); font-size: 13px; margin-top: 2px; }
    .row > svg { color: var(--sub); }
    .switch { width: 52px; height: 32px; border-radius: 16px; background: var(--off); position: relative;
      flex: none; transition: background .15s; }
    .switch::after { content: ""; position: absolute; top: 8px; left: 8px; width: 16px; height: 16px;
      border-radius: 50%; background: #fff; transition: all .15s; }
    .switch.on { background: #1877f2; }
    .switch.on::after { left: 24px; top: 4px; width: 24px; height: 24px; }
    .footer { color: var(--sub); font-size: 13px; padding: 12px; margin: 0 auto; }
    .fab { position: fixed; right: 16px; bottom: max(16px, env(safe-area-inset-bottom)); gap: 10px;
      padding: 16px 20px; border-radius: 16px; background: #1877f2; color: #fff; font-weight: 600;
      box-shadow: 0 4px 12px rgba(0,0,0,.3); }
    .scrim { position: fixed; inset: 0; background: rgba(0,0,0,.5); display: flex; align-items: center;
      justify-content: center; padding: 24px; }
    .dialog { background: var(--card); border-radius: 24px; padding: 8px 0; width: min(420px, 100%); }
  `;

  let host = null;
  let root = null;
  let view = null; // { settings, auto_desktop, identifier, version }
  let feedOpen = false;

  const isDark = () => {
    const html = document.documentElement;
    if (html.classList.contains("__fb-dark-mode")) return true;
    if (html.classList.contains("__fb-light-mode")) return false;
    return matchMedia("(prefers-color-scheme: dark)").matches;
  };

  const switchEl = (on) => `<span class="switch ${on ? "on" : ""}" role="presentation"></span>`;

  const row = (item) => {
    const s = view.settings;
    const disabled = item.key === "desktop_layout" && view.auto_desktop;
    const attrs = item.feed
      ? 'data-feed="1"'
      : `data-key="${item.key}" role="switch" aria-checked="${!!s[item.key]}" aria-disabled="${disabled}"`;
    return `<button class="row" ${attrs}>
        ${item.icon ? svg(ICON[item.icon]) : ""}
        <span class="txt"><div class="title">${t(item.title)}</div>
        ${item.sub ? `<div class="sub">${t(item.sub)}</div>` : ""}</span>
        ${item.feed ? "" : switchEl(s[item.key])}
      </button>`;
  };

  const render = () => {
    if (!root || !view) return;
    const feedItems = FEED.filter((f) => !(f.mobileOnly && view.settings.desktop_layout));
    root.innerHTML = `<style>${CSS}</style>
      <div class="screen ${isDark() ? "dark" : "light"}">
        <header>
          <button class="icon-btn" data-close aria-label="Back">${svg(ICON.back)}</button>
          <h1>${t("sabi_settings")}</h1>
        </header>
        <main>
          ${MAIN.map((g) => `<div class="group">${g.map(row).join("")}</div>`).join("")}
          <button class="footer" data-about>${view.identifier} | v${view.version}</button>
        </main>
        <button class="fab" data-apply>${svg(ICON.bolt)}<span>${t("apply_immediately")}</span></button>
        ${feedOpen ? `<div class="scrim" data-scrim><div class="dialog">
            ${feedItems.map(row).join("")}</div></div>` : ""}
      </div>`;
  };

  const onClick = async (e) => {
    const el = e.target.closest("[data-key],[data-feed],[data-close],[data-apply],[data-about],[data-scrim]");
    if (!el) return;
    if (el.hasAttribute("data-scrim")) {
      if (e.target === el) { feedOpen = false; render(); }
      return;
    }
    if (el.hasAttribute("data-close")) return close();
    if (el.hasAttribute("data-feed")) { feedOpen = true; return render(); }
    if (el.hasAttribute("data-about")) {
      close();
      // Not a Facebook URL, so Rust opens it in the browser.
      location.href = "https://github.com/ycngmn/Nobook";
      return;
    }
    if (el.hasAttribute("data-apply")) {
      close();
      return invoke("apply_settings").catch(() => location.reload());
    }
    const key = el.getAttribute("data-key");
    if (el.getAttribute("aria-disabled") === "true") return;
    try {
      view.settings = await invoke("set_setting", { key, value: !view.settings[key] });
      render();
    } catch (_) {}
  };

  const open = async () => {
    if (host) return;
    try {
      view = await invoke("get_settings");
    } catch (_) {
      return;
    }
    host = document.createElement("div");
    host.id = "__sabi_settings";
    root = host.attachShadow({ mode: "closed" });
    root.addEventListener("click", onClick);
    document.documentElement.appendChild(host);
    feedOpen = false;
    render();
    invoke("settings_overlay", { open: true }).catch(() => {});
  };

  // Returns true if something was closed (used by the back button).
  const close = () => {
    if (!host) return false;
    if (feedOpen) {
      feedOpen = false;
      render();
      return true;
    }
    host.remove();
    host = root = null;
    invoke("settings_overlay", { open: false }).catch(() => {});
    return true;
  };

  nb.openSettings = open;
  nb.closeSettings = close;
})();
