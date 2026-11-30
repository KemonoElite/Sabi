/*
 * Script to add download buttons for stories, stories highlights and reels on Facebook
 * Original Author: @YeiversonYurgaky
 */

(function() {
  // Configuration
  const CONFIG = {
    buttonZIndex: 999999,
    debug: false
  };

  // Global state
  let isProcessing = false;
  let currentContentContainer = null;
  let lastDownloadedUrl = null;
  const DOWNLOAD_BTN_ID = "sabi-global-downloader";

  // Selectors for finding media content
  const SELECTORS = {
    mediaElements: [
      'div[role="dialog"] video:not([hidden])',
      'div[role="dialog"] img[src*="fbcdn"]:not([width="16"]):not([hidden])',
      'div.x1ey2m1c.x9f619.xds687c.x17qophe.x10l6tqk.x13vifvy[role="presentation"] video',
      'div.x1ey2m1c.x9f619.xds687c.x17qophe.x10l6tqk.x13vifvy[role="presentation"] img[src*="fbcdn"]',
      'div[data-pagelet="Story"] video',
      'div[aria-label*="reel"] video',
      'div[data-pagelet="ProfilePhoto"] img[src*="fbcdn"]'
    ],
    containers: [
      'div[role="dialog"]',
      'div[data-pagelet="Story"]',
      'div[aria-label*="story"]',
      '.story-viewer',
      '.story_viewer',
      'div.x1ey2m1c.x9f619.xds687c.x17qophe.x10l6tqk.x13vifvy[role="presentation"]',
      'div[data-pagelet="ProfilePhoto"]',
      'div[aria-label*="photo"]',
      'div[data-pagelet*="ProfileAppSection"]'
    ],
    storyIndicators: [
      'div[data-sigil="story-viewer"]',
      'div[data-sigil="story-popup-header"]',
      'div[data-sigil="story-tray-item"]',
      ".story_body_container",
      ".story_viewer",
      ".story-container",
      'div[aria-label*="highlight"]',
      'div[aria-label*="Highlight"]',
      'div.x1ey2m1c.x9f619.xds687c.x17qophe.x10l6tqk.x13vifvy[role="presentation"]',
      'div[data-pagelet="ProfilePhoto"]'
    ]
  };

  // Utility functions
  const debugLog = (...args) => CONFIG.debug && console.log("[ContentDownloader]", ...args);

  const isElementVisible = (element) => {
    const rect = element.getBoundingClientRect();
    return (
      rect.top >= 0 &&
      rect.left >= 0 &&
      rect.bottom <= (window.innerHeight || document.documentElement.clientHeight)
    );
  };


  // Find the appropriate container for the content
  const findContentContainer = (element) => {
    if (!element) return null;

    for (const selector of SELECTORS.containers) {
      const container = element.closest(selector);
      if (container) return container;
    }

    return element.parentElement;
  };

  // Get the current visible media element
  const getCurrentMediaElement = () => {
    // Try each selector in order of priority
    for (const selector of SELECTORS.mediaElements) {
      const elements = document.querySelectorAll(selector);

      // Find the first visible element
      for (const element of elements) {
        if (isElementVisible(element) && element.src) {
          return element;
        }
      }
    }

    // Fallback: look for any large visible media
    return Array.from(
      document.querySelectorAll('video:not([hidden]), img[src*="fbcdn"]:not([width="16"]):not([hidden])')
    ).find(el => {
      const rect = el.getBoundingClientRect();
      return isElementVisible(el) && rect.width > 150 && rect.height > 150 && el.src;
    });
  };

  // Check if we are in a story or reel view
  const isInStoryOrReelView = () => {
    // URL pattern checks
    const url = window.location.href;
    if (
      url.includes("/stories/") ||
      url.includes("/reel/") ||
      url.includes("/videos/") ||
      url.includes("/watch/?") ||
      url.includes("/photo") ||
      url.includes("/photos/") ||
      url.includes("/highlights/")
    ) {
      return true;
    }

    // Element selectors check
    for (const selector of SELECTORS.storyIndicators) {
      if (document.querySelector(selector)) {
        return true;
      }
    }

    return false;
  };

  // ---- Who posted it and what it says, for the file name ----
  // Facebook's markup differs between layouts and keeps changing, so the
  // creator is found by what's on screen: a name right next to a profile
  // picture (as in the Reels viewer, stories and post headers). Known markup
  // is tried after that. Anything not found is sent as "" and Sabi falls back
  // to the date.
  const textOf = (el) => ((el && (el.innerText || el.textContent)) || "").replace(/\s+/g, " ").trim();
  const ownText = (el) =>
    Array.from(el.childNodes)
      .filter((n) => n.nodeType === 3)
      .map((n) => n.nodeValue)
      .join(" ")
      .replace(/\s+/g, " ")
      .trim();

  const looksLikeName = (s) =>
    s.length >= 2 &&
    s.length <= 60 &&
    /\p{L}.*\p{L}/u.test(s) && // at least two letters (not an icon or a count)
    !/^[\d\s·•:.,]+[smhdwy]?$/i.test(s) &&
    !/https?:|[·•#@]/.test(s);

  const onScreen = (r) =>
    r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;

  // Profile pictures: small, square, loaded from Facebook's image servers.
  const isFbImage = (url) => /fbcdn|scontent|fbsbx/.test(url || "");
  const findAvatars = () => {
    const found = [];
    const consider = (el, url) => {
      if (!isFbImage(url)) return;
      const r = el.getBoundingClientRect();
      const square = Math.abs(r.width - r.height) <= r.width * 0.2;
      if (onScreen(r) && square && r.width >= 20 && r.width <= 96) found.push({ el, r });
    };
    document.querySelectorAll("img").forEach((img) => consider(img, img.currentSrc || img.src));
    document.querySelectorAll("image").forEach((img) =>
      consider(img, img.getAttribute("href") || img.getAttribute("xlink:href"))
    );
    document.querySelectorAll('[style*="background-image"]').forEach((el) => consider(el, el.style.backgroundImage));
    return found;
  };

  // Elements with their own short text, e.g. the span holding a name.
  const textLeaves = () => {
    const out = [];
    for (const el of document.body.querySelectorAll("span, a, strong, h1, h2, h3, h4, div")) {
      const t = ownText(el);
      if (!t || t.length > 60) continue;
      const r = el.getBoundingClientRect();
      if (onScreen(r)) out.push({ el, t, r });
    }
    return out;
  };

  const isBold = (el) => {
    const w = getComputedStyle(el).fontWeight;
    return w === "bold" || parseInt(w, 10) >= 600;
  };

  // The name to the right of a profile picture, on the same line. With
  // several (a post and its comments), the one highest up wins.
  const authorByAvatar = () => {
    const leaves = textLeaves().filter((l) => looksLikeName(l.t));
    let best = null;
    for (const { el: avatarEl, r: a } of findAvatars()) {
      const aMid = a.top + a.height / 2;
      for (const l of leaves) {
        const gap = l.r.left - a.right;
        const lMid = l.r.top + l.r.height / 2;
        if (gap < -4 || gap > 48 || Math.abs(lMid - aMid) > Math.max(a.height / 2, 16)) continue;
        const score = a.top * 10 + gap - (isBold(l.el) ? 20 : 0);
        if (!best || score < best.score)
          best = { score, name: l.t, nameEl: l.el, avatarEl, left: a.left, right: a.right, rect: l.r };
      }
    }
    return best;
  };

  // Backup for when the profile picture isn't an image Sabi can see: the
  // name just left of a "Follow" button on the same line.
  const FOLLOW = ["follow", "seguir", "folgen", "abonnieren", "suivre", "s’abonner", "s'abonner",
    "متابعة", "ফলো করুন", "追蹤", "關注", "フォロー"];
  const authorByFollow = () => {
    const leaves = textLeaves();
    const buttons = leaves.filter((l) => FOLLOW.includes(l.t.toLowerCase()));
    let best = null;
    for (const b of buttons) {
      const bMid = b.r.top + b.r.height / 2;
      for (const l of leaves) {
        if (l === b || !looksLikeName(l.t) || FOLLOW.includes(l.t.toLowerCase())) continue;
        const gap = b.r.left - l.r.right;
        if (gap < -4 || gap > 120 || Math.abs(l.r.top + l.r.height / 2 - bMid) > 24) continue;
        const score = b.r.top * 10 + gap;
        if (!best || score < best.score) best = { score, name: l.t, nameEl: l.el, left: l.r.left, right: l.r.left, rect: l.r };
      }
    }
    return best;
  };

  const authorByMarkup = (scope) => {
    const selectors = [
      '[data-ad-rendering-role="profile_name"]',
      "h2 a", "h3 a", "h4 a",
      "h2 strong", "h3 strong", "h4 strong",
      'a[role="link"] strong',
    ];
    for (const sel of selectors) {
      for (const el of scope.querySelectorAll(sel)) {
        const t = textOf(el);
        if (looksLikeName(t)) return t;
      }
    }
    const labelled = scope.querySelector('[aria-label*=" by "]');
    const m = labelled && labelled.getAttribute("aria-label").match(/ by (.{2,60})$/);
    return m ? m[1].trim() : "";
  };

  // Text with its line breaks kept (one line per paragraph), spaces squeezed.
  const linesOf = (el) =>
    ((el && (el.innerText || el.textContent)) || "")
      .split("\n")
      .map((l) => l.replace(/\s+/g, " ").trim())
      .filter(Boolean)
      .join("\n");

  // The caption: the longest text block just under the creator's name and
  // lined up with it. Sabi removes the "more"/"less" link and splits off
  // the hashtags.
  const captionNear = (found) => {
    let longest = { text: "", el: null, area: Infinity };
    // The caption ends with the "more"/"less" link: the longest block that
    // ends with it is the whole caption, without labels around it.
    let withToggle = null;
    for (const el of document.body.querySelectorAll("div, span, p")) {
      const r = el.getBoundingClientRect();
      if (!onScreen(r) || r.height > innerHeight * 0.6) continue;
      if (r.top < found.rect.top + found.rect.height / 2 || r.top > found.rect.bottom + 160) continue;
      if (Math.abs(r.left - found.left) > 80 || r.left > found.right + 80) continue;
      const t = linesOf(el);
      if (t.length < 2 || t.includes(found.name)) continue;
      const area = r.width * r.height;
      if (t.length > longest.text.length || (t.length === longest.text.length && area < longest.area)) {
        longest = { text: t, el, area };
      }
      const toggle = lastToggle(el, TOGGLES);
      const word = toggle ? linesOf(toggle) : "";
      const endsWithToggle = toggle && t.toLowerCase().endsWith(word.toLowerCase());
      const rest = endsWithToggle ? t.slice(0, t.length - word.length).trim() : "";
      if (rest.length >= 2) {
        const longer = !withToggle || t.length > withToggle.text.length;
        const tighter = withToggle && t.length === withToggle.text.length && area < withToggle.area;
        if (longer || tighter) withToggle = { text: t, el, area };
      }
    }
    const pick = withToggle || longest;
    return { text: pick.text, el: pick.el };
  };

  // Facebook's "… more" / "less" links at the end of a caption.
  const MORE = ["more", "see more", "ver más", "mehr anzeigen", "voir plus", "ver mais"];
  const LESS = ["less", "see less", "ver menos", "weniger anzeigen", "voir moins"];
  const TOGGLES = MORE.concat(LESS);
  const lastToggle = (el, words) => {
    if (!el) return null;
    let last = null;
    for (const t of el.querySelectorAll("*")) {
      const own = ownText(t).replace(/^(\u2026|\.\.\.)\s*/, "").toLowerCase();
      if (words.includes(own)) last = t;
    }
    return last;
  };
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  // A collapsed caption ("T... more") hides the rest of the text and the
  // hashtags. Tap "more", read it, then tap "less" to leave it as it was.
  const fullCaption = async (found) => {
    const first = captionNear(found);
    const more = lastToggle(first.el, MORE);
    if (!more) return first.text;
    try {
      more.click();
      await sleep(400);
      const again = authorByAvatar() || authorByFollow() || found;
      const expanded = captionNear(again);
      if (expanded.text.length > first.text.length) {
        const less = lastToggle(expanded.el, LESS);
        if (less) less.click();
        return expanded.text;
      }
    } catch (_) {}
    return first.text; // Sabi drops the cut-off word
  };

  // Facebook shortens long names ("Sugarcoatedk..."). The full one is often
  // in a label on the name or the profile picture.
  const fullName = (found) => {
    const name = found.name;
    const cut = /(\u2026|\.\.\.)$/;
    if (!cut.test(name)) return name;
    const prefix = name.replace(cut, "").trim().toLowerCase();
    const near = (el) => el && el.closest('a, [role="link"], [role="button"]');
    for (const el of [found.nameEl, near(found.nameEl), found.avatarEl, near(found.avatarEl)]) {
      if (!el) continue;
      for (const attr of ["aria-label", "title", "alt"]) {
        let v = (el.getAttribute(attr) || "").trim();
        if (!v.toLowerCase().startsWith(prefix) || v.length <= prefix.length) continue;
        v = v.split(/[’']s\b| profile|,/)[0].trim(); // "Name's profile picture" → "Name"
        if (v.length > prefix.length && v.length <= 80) return v;
      }
    }
    return name;
  };

  // The smallest block around the media that belongs to one post or viewer.
  const postScope = (media) =>
    (media && media.closest('[role="article"], [data-tracking-duration-id], div[data-pagelet="Story"], div[role="dialog"]')) ||
    document.body;

  const captionByMarkup = (scope, author) => {
    const message = scope.querySelector('[data-ad-preview="message"], [data-ad-comet-preview="message"]');
    if (textOf(message)) return textOf(message);
    let best = "";
    for (const el of scope.querySelectorAll('div[dir="auto"], span[dir="auto"]')) {
      const t = textOf(el);
      if (t.length > best.length && t.length >= 8 && (!author || !t.includes(author))) best = t;
    }
    return best;
  };

  // Resolves to { author, title } (title is the raw caption, lines kept).
  const describeMedia = async (media) => {
    try {
      const found = authorByAvatar() || authorByFollow();
      if (found) {
        const caption = (await fullCaption(found)) || captionByMarkup(postScope(media), found.name);
        return { author: fullName(found), title: caption };
      }
      const scope = postScope(media);
      const author = authorByMarkup(scope);
      return { author, title: captionByMarkup(scope, author) };
    } catch (_) {
      return { author: "", title: "" };
    }
  };

  // Download media from URL
  const downloadMedia = (url, about) => {
    Promise.all([fetch(url).then(response => response.blob()), Promise.resolve(about)])
      .then(([blob, about]) => {
        if (window.DownloadBridge && window.DownloadBridge.downloadBase64File) {
          const reader = new FileReader();
          reader.onloadend = function() {
            if (reader.result) {
              window.DownloadBridge.downloadBase64File(
                reader.result,
                blob.type || "image/jpeg",
                about
              );
            }
          };
          reader.readAsDataURL(blob);
        }
      })
      .catch(err => {
        console.error("Error downloading media:", err);
      });
  };

  // Extract and download videos or images
  const extractAndDownloadMedia = () => {
    // Find current media element
    const mediaElement = getCurrentMediaElement();
    // Read the name and text now, before the viewer moves on (a promise).
    const about = describeMedia(mediaElement);

    if (mediaElement && mediaElement.src && mediaElement.src !== lastDownloadedUrl) {
      downloadMedia(mediaElement.src, about);
      lastDownloadedUrl = mediaElement.src;
      return;
    }

    // Get container to search in
    const container = currentContentContainer || document.body;

    // Find videos first
    const videoElement = container.querySelector("video:not([hidden])");
    if (videoElement && videoElement.src && videoElement.src !== lastDownloadedUrl) {
      downloadMedia(videoElement.src, about);
      lastDownloadedUrl = videoElement.src;
      return;
    }

    // If no video, try with images
    const images = Array.from(container.querySelectorAll("img"))
      .filter(img =>
        img.src &&
        !img.src.includes("data:image") &&
        img.src !== lastDownloadedUrl
      )
      .filter(img => {
        const rect = img.getBoundingClientRect();
        return rect.width >= 100 && rect.height >= 100 && isElementVisible(img);
      })
      .sort((a, b) => {
        const areaA = a.getBoundingClientRect().width * a.getBoundingClientRect().height;
        const areaB = b.getBoundingClientRect().width * b.getBoundingClientRect().height;
        return areaB - areaA; // Largest first
      });

    if (images.length > 0) {
      downloadMedia(images[0].src, about);
      lastDownloadedUrl = images[0].src;
      return;
    }

    // Try background images as last resort
    const backgroundElements = Array.from(container.querySelectorAll("*"));

    for (const el of backgroundElements) {
      const style = window.getComputedStyle(el);
      const bgImage = style.backgroundImage;

      if (
        bgImage &&
        bgImage !== "none" &&
        (bgImage.includes("fbcdn.net") || bgImage.includes("fbsbx.com"))
      ) {
        const imageUrl = bgImage.replace(/^url\(['"](.+)['"]\)$/, "$1");

        if (imageUrl !== lastDownloadedUrl) {
          downloadMedia(imageUrl, about);
          lastDownloadedUrl = imageUrl;
          return;
        }
      }
    }

    // Nothing found
    debugLog("No media content found to download");
  };

  // Create and manage download button
  const createDownloadButton = () => {
    // Add CSS for the button
    const css = `
      #${DOWNLOAD_BTN_ID} {
        position: fixed;
        top: 70px;
        right: 15px;
        width: 40px;
        height: 40px;
        background-color: rgba(0, 0, 0, 0.7);
        color: white;
        border-radius: 50%;
        z-index: ${CONFIG.buttonZIndex};
        border: none;
        display: none;
        align-items: center;
        justify-content: center;
        font-size: 20px;
        box-shadow: 0 2px 5px rgba(0,0,0,0.3);
        cursor: pointer;
        background-image: url('data:image/svg+xml;utf8,<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 960 960" fill="white"><path d="M480,640L280,440L336,384L440,488L440,160L520,160L520,488L624,384L680,440L480,640ZM240,800Q207,800 183.5,776.5Q160,753 160,720L160,600L240,600L240,720Q240,720 240,720Q240,720 240,720L720,720Q720,720 720,720Q720,720 720,720L720,600L800,600L800,720Q800,753 776.5,776.5Q753,800 720,800L240,800Z"/></svg>');
        background-repeat: no-repeat;
        background-position: center;
        background-size: 24px;
      }
      #${DOWNLOAD_BTN_ID}.visible {
        display: flex !important;
      }
    `;

    const style = document.createElement("style");
    style.textContent = css;
    document.head.appendChild(style);

    // Create button element
    const btn = document.createElement("button");
    btn.id = DOWNLOAD_BTN_ID;
    btn.setAttribute("aria-label", "Download content");

    btn.addEventListener("click", () => {
      // Reset state
      currentContentContainer = null;
      lastDownloadedUrl = null;

      // Find current media and container
      const mediaElement = getCurrentMediaElement();
      if (mediaElement) {
        currentContentContainer = findContentContainer(mediaElement);
      }

      extractAndDownloadMedia();
    });

    document.body.appendChild(btn);

    return btn;
  };

  // Show/hide download button based on context
  const updateButtonVisibility = () => {
    let btn = document.getElementById(DOWNLOAD_BTN_ID);
    if (!btn) btn = createDownloadButton();

    if (isInStoryOrReelView() && !isFeed()) {
      const mediaElement = getCurrentMediaElement();

      // Always hide "Open in App" buttons
      hideOpenAppButtons();

      if (mediaElement) {
        currentContentContainer = findContentContainer(mediaElement);
        btn.classList.add("visible");
        return;
      }

      // Special case for highlighted stories
      const highlightedStoryContainer = document.querySelector(
        'div.x1ey2m1c.x9f619.xds687c.x17qophe.x10l6tqk.x13vifvy[role="presentation"]'
      );

      if (highlightedStoryContainer) {
        const mediaInHighlight = highlightedStoryContainer.querySelector(
          'video, img[src*="fbcdn"]'
        );

        if (mediaInHighlight && isElementVisible(mediaInHighlight)) {
          currentContentContainer = highlightedStoryContainer;
          btn.classList.add("visible");
          return;
        }
      }
    }

    // Hide button if not in relevant view
    btn.classList.remove("visible");
    currentContentContainer = null;
  };

  const hideOpenAppButtons = (root = document) => {
        // Find all div[role="button"] elements
        const buttons = root.querySelectorAll('div[role="button"]');

        buttons.forEach(button => {
          // Check if it contains div.fl.ac with a span containing the 󱥬 symbol
          const flAcDiv = button.querySelector('div.fl.ac');

          if (flAcDiv) {
            const span = flAcDiv.querySelector('span');
            if (span && span.textContent.includes('󱥬')) {
              button.style.display = 'none';
            }
          }
        });
  };

  // Main processing function
  const processPage = () => {
    if (isProcessing) return;
    isProcessing = true;

    try {
      updateButtonVisibility();
    } finally {
      isProcessing = false;
    }
  };

  // Initialize
  const init = () => {
    // Reset state
    currentContentContainer = null;
    lastDownloadedUrl = null;

    // Initial check
    processPage();

    // Set up DOM observer
    const observer = new MutationObserver(mutations => {
      const hasRelevantChanges = mutations.some(
        mutation =>
          (mutation.type === "childList" && mutation.addedNodes.length > 0) ||
          (mutation.type === "attributes" &&
            (mutation.target.tagName === "VIDEO" ||
             mutation.target.tagName === "IMG"))
      );
      if (hasRelevantChanges) processPage();
    });

    observer.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["src", "style", "class"]
    });
  };

  // Start when document is ready
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();