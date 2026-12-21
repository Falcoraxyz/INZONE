//! JavaScript that Search adds to its pages. It runs at document creation so
//! hidden selectors and cosmetic ad rules are in place before the page paints,
//! and it carries the small native bridges for shortcuts, find, reading mode
//! and the hide picker.

use serde_json::json;

pub const AD_SELECTORS: &[&str] = &[
    "ins.adsbygoogle",
    ".adsbygoogle",
    "[id^=\"google_ads\"]",
    "[id*=\"google_ads_\"]",
    "iframe[src*=\"doubleclick.net\"]",
    "iframe[src*=\"googlesyndication.com\"]",
    "iframe[src*=\"googleadservices.com\"]",
    "iframe[src*=\"amazon-adsystem.com\"]",
    "iframe[src*=\"taboola.com\"]",
    "iframe[src*=\"outbrain.com\"]",
    "iframe[src*=\"criteo.com\"]",
    "iframe[src*=\"pubmatic.com\"]",
    "iframe[src*=\"rubiconproject.com\"]",
    "img[src*=\"doubleclick.net\"]",
    "img[src*=\"googleadservices.com\"]",
    "img[src*=\"googlesyndication.com\"]",
    "img[src*=\"amazon-adsystem.com\"]",
    "[data-ad-slot]",
    "[data-ad-client]",
    "[data-testid=\"ad-slot\"]",
    "[id^=\"ad-banner\"]",
    "[id^=\"ad-wrapper\"]",
    "[id^=\"ad-container\"]",
    ".ad-banner",
    ".ad-container",
    ".ad-slot",
    ".ad-wrapper",
    ".advertisement",
    ".sponsored-content",
    "[aria-label=\"Advertisement\"]",
    "a[href*=\"doubleclick.net\"]",
];

/// The one script every tab starts with. `adblock` and `paused` are the state
/// at the moment the tab's webview was created; later changes are pushed into
/// the live page as they happen.
pub fn init_script(adblock: bool, paused: &[String], combos: &[String], pip_combo: &str) -> String {
    let paused_json = serde_json::to_string(paused).unwrap_or_else(|_| "[]".into());
    let ad_json = serde_json::to_string(&AD_SELECTORS).unwrap_or_else(|_| "[]".into());
    let combos_json = serde_json::to_string(combos).unwrap_or_else(|_| "[]".into());
    let pip_json = serde_json::to_string(pip_combo).unwrap_or_else(|_| "\"\"".into());
    INIT_TEMPLATE
        .replace("__AD_GLOBAL__", if adblock { "true" } else { "false" })
        .replace("__PAUSED_SITES__", &paused_json)
        .replace("__AD_SELECTORS__", &ad_json)
        .replace("__COMBOS__", &combos_json)
        .replace("__PIP_COMBO__", &pip_json)
}

/// Update the combinations a live page forwards, without reloading it.
pub fn combos_script(combos: &[String], pip_combo: &str) -> String {
    let combos_json = serde_json::to_string(combos).unwrap_or_else(|_| "[]".into());
    let pip_json = serde_json::to_string(pip_combo).unwrap_or_else(|_| "\"\"".into());
    format!("window.__inzoneCombos = {combos_json}; window.__inzonePipCombo = {pip_json};")
}

const INIT_TEMPLATE: &str = r##"(function () {
  'use strict';
  try {
    if (window.__searchInit) return;
    window.__searchInit = true;

    const IS_TOP = (window.top === window);
    const AD_GLOBAL = __AD_GLOBAL__;
    const PAUSED_SITES = __PAUSED_SITES__;
    const AD_SELECTORS = __AD_SELECTORS__;
    const HIDDEN_KEY = '__search_hidden_rules__';
    const ADS_OFF_KEY = '__search_ads_off__';

    function send(obj) {
      try { if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(JSON.stringify(obj)); } catch (e) {}
    }

    function ensureStyle(id, css) {
      try {
        let s = document.getElementById(id);
        if (!s) {
          const root = document.head || document.documentElement;
          if (!root) return null;
          s = document.createElement('style');
          s.id = id;
          s.setAttribute('data-search', '1');
          root.appendChild(s);
        }
        s.textContent = css;
        return s;
      } catch (e) { return null; }
    }

    function readLocal(key, fallback) {
      try { const v = localStorage.getItem(key); return v === null ? fallback : JSON.parse(v); } catch (e) { return fallback; }
    }
    function writeLocal(key, value) {
      try { localStorage.setItem(key, JSON.stringify(value)); return true; } catch (e) { return false; }
    }

    // ---- Hidden elements: stored per origin in localStorage and read at
    // document start, before the page has painted a frame. ----
    function applyHidden() {
      const rules = readLocal(HIDDEN_KEY, []);
      const list = Array.isArray(rules) ? rules.filter(function (s) { return typeof s === 'string' && s.length > 0; }) : [];
      if (!list.length) {
        const old = document.getElementById('__search_hidden_style');
        if (old) old.remove();
        return;
      }
      const css = list.map(function (s) { return s + '{display:none!important}'; }).join('\n');
      if (!ensureStyle('__search_hidden_style', css)) {
        // documentElement/head not ready yet; try once the document exists.
        document.addEventListener('DOMContentLoaded', function () { ensureStyle('__search_hidden_style', css); }, { once: true });
      }
    }
    // The browser's own list is authoritative: a sync replaces what is
    // stored, so un-hiding something takes effect on the next sync too.
    window.__searchHiddenSync = function (selectors) {
      const next = [];
      (Array.isArray(selectors) ? selectors : []).forEach(function (s) {
        if (typeof s === 'string' && s && next.indexOf(s) < 0) next.push(s);
      });
      writeLocal(HIDDEN_KEY, next);
      applyHidden();
    };
    applyHidden();

    // ---- Cosmetic ad hiding. Network-level filtering is handled outside the
    // page; this stops the usual ad slots and sponsored boxes from painting. ----
    const AD_CSS = AD_SELECTORS.map(function (s) { return s + '{display:none!important}'; }).join('\n');
    function sitePausedHere() {
      const host = (location.hostname || '').toLowerCase().replace(/\.$/, '');
      if (!host) return false;
      for (const site of PAUSED_SITES) {
        const s = String(site || '').toLowerCase().replace(/\.$/, '');
        if (!s) continue;
        if (host === s || (s.indexOf('.') >= 0 && host.endsWith('.' + s))) return true;
      }
      return false;
    }
    function applyAds() {
      let offByLocal = false;
      try { offByLocal = localStorage.getItem(ADS_OFF_KEY) === '1'; } catch (e) {}
      const on = AD_GLOBAL && !sitePausedHere() && !offByLocal;
      if (on) ensureStyle('__search_adblock_style', AD_CSS);
      else { const old = document.getElementById('__search_adblock_style'); if (old) old.remove(); }
    }
    window.__searchSetAds = function (on) {
      if (on) { try { localStorage.removeItem(ADS_OFF_KEY); } catch (e) {} ensureStyle('__search_adblock_style', AD_CSS); }
      else { try { localStorage.setItem(ADS_OFF_KEY, '1'); } catch (e) {} const old = document.getElementById('__search_adblock_style'); if (old) old.remove(); }
    };
    applyAds();

    // ---- Find highlight styles (CSS Custom Highlight API: no DOM changes). ----
    ensureStyle('__search_base_style',
      '::highlight(__search_find){background-color:rgba(255,214,0,.52);color:inherit;}' +
      '::highlight(__search_find_current){background-color:#ff8a00;color:#111;}' +
      '#__search_hide_overlay{position:fixed;pointer-events:none;z-index:2147483646;box-sizing:border-box;' +
      'border:2px solid #ff9500;background:rgba(255,149,0,.16);border-radius:3px;display:none;}'
    );

    // ---- Float the video. Picture-in-picture only works from a real user
    // gesture, so this runs inside the page's own keydown, never from an
    // injected call that has lost the activation. ----
    function floatVideo() {
      try {
        if (document.pictureInPictureElement) {
          document.exitPictureInPicture().then(
            function () { send({ type: 'pip', ok: true, off: true }); },
            function () {}
          );
          return;
        }
        const videos = Array.from(document.querySelectorAll('video'));
        if (!videos.length) { send({ type: 'pip', ok: false }); return; }
        const size = function (v) {
          const r = v.getBoundingClientRect();
          return Math.max(0, r.width) * Math.max(0, r.height) + (v.paused ? 0 : 1e10);
        };
        videos.sort(function (a, b) { return size(b) - size(a); });
        const v = videos[0];
        if (v.requestPictureInPicture) {
          const p = v.requestPictureInPicture();
          if (p && p.then) p.then(
            function () { send({ type: 'pip', ok: true }); },
            function () { send({ type: 'pip', ok: false }); }
          );
          return;
        }
        if (v.webkitEnterFullscreen) {
          v.webkitEnterFullscreen();
          send({ type: 'pip', ok: true });
          return;
        }
        send({ type: 'pip', ok: false });
      } catch (e) {
        send({ type: 'pip', ok: false });
      }
    }
    window.__searchFloatVideo = floatVideo;

    // ---- Shortcuts. WebView2's own browser keys are disabled, so page
    // keydowns are captured here and handed to the browser's UI. ----
    if (IS_TOP) {
      // The browser sends the list of combinations in effect; this only has
      // to recognise them and pass them on, so rebinding one needs no page
      // reload (the app updates the list in place).
      window.__inzoneCombos = __COMBOS__;
      window.__inzonePipCombo = __PIP_COMBO__;
      const keyNames = {
        'ArrowLeft': 'left', 'ArrowRight': 'right', 'ArrowUp': 'up', 'ArrowDown': 'down',
        'Tab': 'tab', 'Enter': 'enter', 'Escape': 'escape', 'Backspace': 'backspace',
        'Delete': 'delete', 'Space': 'space', ' ': 'space',
        ',': 'comma', '-': 'minus', '=': 'equals', '+': 'plus', '|': 'pipe',
        '\\': 'backslash', '[': 'openbracket', ']': 'closebracket', ';': 'semicolon',
        "'": 'quote', '/': 'slash', '.': 'period'
      };
      function comboOf(e) {
        const parts = [];
        if (e.ctrlKey || e.metaKey) parts.push('ctrl');
        if (e.shiftKey) parts.push('shift');
        if (e.altKey) parts.push('alt');
        const k = e.key || '';
        let name = null;
        if (/^F\d{1,2}$/.test(k)) name = k.toLowerCase();
        else if (k.length === 1) {
          if (/[a-zA-Z]/.test(k)) name = k.toLowerCase();
          else if (/[0-9]/.test(k)) name = k;
          else name = keyNames[k] || null;
        } else name = keyNames[k] || null;
        if (!name) return null;
        parts.push(name);
        const combo = parts.join('+');
        return (window.__inzoneCombos || []).indexOf(combo) >= 0 ? combo : null;
      }
      window.addEventListener('keydown', function (e) {
        const combo = comboOf(e);
        if (!combo) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        // Picture-in-picture has to run inside the key press itself.
        if (combo === window.__inzonePipCombo) { floatVideo(); return; }
        send({ type: 'shortcut', combo: combo });
      }, true);

      // A click on the page while the field is open over it puts the field away.
      window.addEventListener('pointerdown', function () {
        send({ type: 'page-pointer' });
      }, true);
      window.addEventListener('focus', function () {
        send({ type: 'page-focus' });
      }, true);
    }

    // ---- Scroll position helpers for the browser's back/forward feel. ----
    window.__searchScroll = function (dir) {
      if (dir === 'top') window.scrollTo({ top: 0, behavior: 'instant' });
      else if (dir === 'bottom') window.scrollTo({ top: document.documentElement.scrollHeight, behavior: 'instant' });
    };

    // ---- Find in page. ----
    const FIND = { ranges: [], index: -1, query: '' };
    function supportsHighlights() {
      return (typeof CSS !== 'undefined' && CSS.highlights && typeof Highlight !== 'undefined');
    }
    function findCurrentRange() {
      if (!FIND.ranges.length || FIND.index < 0) return null;
      return FIND.ranges[FIND.index] || null;
    }
    function paintFind() {
      if (!supportsHighlights()) return;
      CSS.highlights.clear();
      if (FIND.ranges.length) {
        CSS.highlights.set('__search_find', new Highlight(...FIND.ranges));
        const cur = findCurrentRange();
        if (cur) CSS.highlights.set('__search_find_current', new Highlight(cur));
      }
    }
    function reportFind() {
      send({ type: 'find', current: FIND.ranges.length ? FIND.index + 1 : 0, total: FIND.ranges.length });
    }
    function scrollToCurrentFind() {
      const r = findCurrentRange();
      if (!r) return;
      const node = r.startContainer;
      const el = node && (node.parentElement || node.parentNode);
      if (el && el.scrollIntoView) {
        try { el.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' }); } catch (e) { el.scrollIntoView(); }
      }
    }
    window.__searchFindRun = function (query) {
      try {
        // Without the Highlight API the matches still count and scroll;
        // they just aren't painted. Never nothing at all.
        const q = String(query || '');
        if (!q || q === FIND.query && FIND.ranges.length) { reportFind(); return; }
        FIND.query = q; FIND.ranges = []; FIND.index = -1;
        paintFind();
        if (q) {
          const needle = q.toLocaleLowerCase();
          const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT, {
            acceptNode: function (node) {
              const p = node.parentElement;
              if (!p) return NodeFilter.FILTER_REJECT;
              const tag = p.tagName;
              if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'NOSCRIPT' || tag === 'TEXTAREA' || tag === 'OPTION' || tag === 'TITLE') return NodeFilter.FILTER_REJECT;
              if (p.closest && p.closest('[aria-hidden="true"]')) return NodeFilter.FILTER_REJECT;
              if (p.getClientRects && p.getClientRects().length === 0) return NodeFilter.FILTER_REJECT;
              const v = node.nodeValue || '';
              if (!v || !v.trim()) return NodeFilter.FILTER_REJECT;
              return NodeFilter.FILTER_ACCEPT;
            }
          });
          let count = 0;
          while (count < 4000) {
            const node = walker.nextNode();
            if (!node) break;
            const text = (node.nodeValue || '').toLocaleLowerCase();
            let from = 0;
            while (count < 4000) {
              const at = text.indexOf(needle, from);
              if (at < 0) break;
              const range = document.createRange();
              range.setStart(node, at);
              range.setEnd(node, at + q.length);
              FIND.ranges.push(range);
              count++;
              from = at + Math.max(1, q.length);
            }
          }
          if (FIND.ranges.length) FIND.index = 0;
        }
        paintFind();
        scrollToCurrentFind();
        reportFind();
      } catch (e) {
        send({ type: 'find', current: 0, total: 0 });
      }
    };
    window.__searchFindStep = function (delta) {
      if (!FIND.ranges.length) { reportFind(); return; }
      const n = FIND.ranges.length;
      FIND.index = ((FIND.index + (delta || 1)) % n + n) % n;
      paintFind();
      scrollToCurrentFind();
      reportFind();
    };
    window.__searchFindClear = function () {
      FIND.query = ''; FIND.ranges = []; FIND.index = -1;
      if (supportsHighlights()) { try { CSS.highlights.clear(); } catch (e) {} }
    };

    // ---- Hide picker. ----
    const HIDE = { active: false, overlay: null, onMove: null, onClick: null, onKey: null };
    function hideCleanup() {
      HIDE.active = false;
      if (HIDE.overlay && HIDE.overlay.parentNode) HIDE.overlay.parentNode.removeChild(HIDE.overlay);
      HIDE.overlay = null;
      if (HIDE.onMove) window.removeEventListener('mousemove', HIDE.onMove, true);
      if (HIDE.onClick) window.removeEventListener('click', HIDE.onClick, true);
      if (HIDE.onKey) window.removeEventListener('keydown', HIDE.onKey, true);
      HIDE.onMove = HIDE.onClick = HIDE.onKey = null;
    }
    function cssEscape(s) {
      if (window.CSS && CSS.escape) return CSS.escape(s);
      return String(s).replace(/[^a-zA-Z0-9_-]/g, function (c) { return '\\' + c; });
    }
    function cssPath(el) {
      if (!el || el.nodeType !== 1) return '';
      const parts = [];
      let cur = el;
      while (cur && cur.nodeType === 1 && cur !== document.documentElement) {
        if (cur === document.body) { parts.unshift('body'); break; }
        let part = cur.localName || cur.tagName.toLowerCase();
        if (cur.id && /^[A-Za-z][A-Za-z0-9_:-]*$/.test(cur.id)) {
          const escaped = cssEscape(cur.id);
          let unique = false;
          try { unique = document.querySelectorAll('#' + escaped).length === 1; } catch (e) {}
          if (unique) { parts.unshift('#' + escaped); break; }
          part += '#' + escaped;
        } else {
          const classes = Array.from(cur.classList || []).filter(function (c) {
            return c && !c.startsWith('__search') && !/^(ng-|css-|sc-|jsx-)/.test(c) && !/[0-9a-f]{6,}/i.test(c);
          }).slice(0, 2);
          if (classes.length) part += classes.map(function (c) { return '.' + cssEscape(c); }).join('');
        }
        let nth = 1, sib = cur;
        while ((sib = sib.previousElementSibling)) {
          if ((sib.localName || '').toLowerCase() === (cur.localName || '').toLowerCase()) nth++;
        }
        const parent = cur.parentElement;
        let totalSame = 0;
        if (parent) {
          for (const ch of parent.children) if ((ch.localName || '').toLowerCase() === (cur.localName || '').toLowerCase()) totalSame++;
        }
        if (totalSame > 1) part += ':nth-of-type(' + nth + ')';
        parts.unshift(part);
        cur = cur.parentElement;
        if (parts.length >= 6) break;
      }
      return parts.join(' > ');
    }
    window.__searchHideStart = function () {
      try {
        hideCleanup();
        HIDE.active = true;
        const overlay = document.createElement('div');
        overlay.id = '__search_hide_overlay';
        (document.documentElement || document.body).appendChild(overlay);
        HIDE.overlay = overlay;
        let hovered = null;
        HIDE.onMove = function (e) {
          const under = document.elementFromPoint(e.clientX, e.clientY);
          hovered = (under && under !== overlay) ? under : null;
          if (!hovered || hovered === document.documentElement || hovered === document.body) { overlay.style.display = 'none'; return; }
          const r = hovered.getBoundingClientRect();
          overlay.style.display = 'block';
          overlay.style.left = r.left + 'px';
          overlay.style.top = r.top + 'px';
          overlay.style.width = Math.max(0, r.width) + 'px';
          overlay.style.height = Math.max(0, r.height) + 'px';
        };
        HIDE.onClick = function (e) {
          e.preventDefault();
          e.stopImmediatePropagation();
          e.stopPropagation();
          const target = (hovered && document.contains(hovered)) ? hovered : document.elementFromPoint(e.clientX, e.clientY);
          const selector = (target && target !== document.documentElement && target !== document.body && target !== overlay) ? cssPath(target) : '';
          hideCleanup();
          if (selector) send({ type: 'hide', selector: selector });
          else send({ type: 'hide-cancel' });
        };
        HIDE.onKey = function (e) {
          if (e.key === 'Escape') {
            e.preventDefault();
            e.stopImmediatePropagation();
            hideCleanup();
            send({ type: 'hide-cancel' });
          }
        };
        window.addEventListener('mousemove', HIDE.onMove, true);
        window.addEventListener('click', HIDE.onClick, true);
        window.addEventListener('keydown', HIDE.onKey, true);
      } catch (e) { send({ type: 'hide-cancel' }); }
    };
    window.__searchHideCancel = function () { hideCleanup(); };

    // ---- Reading mode: find the article, keep the words, drop the rest. ----
    window.__searchReader = function () {
      try {
        if (document.getElementById('__search_reader_root')) { send({ type: 'reader', ok: false, error: 'already' }); return; }
        const esc = function (s) {
          return String(s == null ? '' : s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
        };
        const absolute = function (u) {
          if (!u) return '';
          try { const x = new URL(u, location.href); return (x.protocol === 'http:' || x.protocol === 'https:' || x.protocol === 'data:') ? x.href : ''; } catch (e) { return ''; }
        };
        const textOf = function (el) { return ((el && (el.innerText || el.textContent)) || '').replace(/\s+/g, ' ').trim(); };
        const candidates = Array.from(document.querySelectorAll(
          'article, main, [role="main"], [itemprop="articleBody"], .post-content, .entry-content, .article-content, .article-body, .post-body, .story-body, .markdown-body, #article, #content, .content, div, section'
        ));
        let best = null, bestScore = 0;
        for (const el of candidates) {
          const tag = (el.localName || '').toLowerCase();
          if (tag === 'body' || tag === 'html') continue;
          const text = textOf(el);
          const len = text.length;
          if (len < 180) continue;
          let linkChars = 0;
          for (const a of el.querySelectorAll('a')) linkChars += textOf(a).length;
          const linkDensity = linkChars / Math.max(1, len);
          const pCount = el.querySelectorAll('p').length;
          const commas = (text.match(/[,.;:!?]/g) || []).length;
          let score = len + pCount * 90 + Math.min(commas, 80) * 12;
          if (tag === 'article') score += 500;
          else if (tag === 'main') score += 300;
          if (el.getAttribute('role') === 'main' || el.getAttribute('itemprop') === 'articleBody') score += 350;
          if (linkDensity > 0.35) score -= len * (0.7 + linkDensity);
          if (len < 350 && pCount < 2 && tag !== 'article' && tag !== 'main') score -= 250;
          // Avoid a wrapper that simply contains a better article candidate.
          if (el.querySelector('article') && tag !== 'article') score -= 220;
          if (score > bestScore) { bestScore = score; best = el; }
        }
        if (!best) { send({ type: 'reader', ok: false, error: 'no article' }); return; }
        const clone = best.cloneNode(true);
        const junkSelector = 'script,style,noscript,template,iframe,object,embed,form,button,input,select,textarea,dialog,nav,aside,footer,header,menu,svg,canvas,video,audio,map,[role="navigation"],[role="banner"],[role="contentinfo"],[role="complementary"],[role="search"],[role="dialog"],[aria-hidden="true"],[hidden]';
        clone.querySelectorAll(junkSelector).forEach(function (n) { n.remove(); });
        // Remove link farms, share rails and empty decoration inside the clone.
        clone.querySelectorAll('*').forEach(function (n) {
          const t = textOf(n);
          const aChars = Array.from(n.querySelectorAll('a')).reduce(function (s, a) { return s + textOf(a).length; }, 0);
          if (t.length > 0 && t.length < 400 && aChars / t.length > 0.72 && n.querySelectorAll('p').length === 0 && (n.localName !== 'p' || n.querySelectorAll('a').length > 0 && aChars / t.length > 0.6)) n.remove();
        });
        let contentText = textOf(clone);
        if (contentText.length < 220) { send({ type: 'reader', ok: false, error: 'too short' }); return; }
        // Clean every surviving element: keep only safe links, image sources and basic block tags.
        clone.querySelectorAll('*').forEach(function (n) {
          if (n.localName === 'img') {
            const src = absolute(n.getAttribute('src') || n.getAttribute('data-src') || '');
            if (src && src.indexOf('data:') !== 0 && src.length > 20 && !/pixel|tracker|1x1|spacer/i.test(src)) {
              n.setAttribute('src', src); n.setAttribute('loading', 'lazy'); n.setAttribute('referrerpolicy', 'no-referrer');
            } else if (src.indexOf('data:image/') === 0) { n.setAttribute('src', src); }
            else { n.remove(); return; }
          } else if (n.localName === 'a') {
            const href = absolute(n.getAttribute('href') || '');
            if (href) n.setAttribute('href', href); else n.removeAttribute('href');
            n.setAttribute('rel', 'noreferrer');
            if (/^https?:/i.test(href) && href.split('#')[0] !== location.href.split('#')[0]) n.setAttribute('target', '_blank');
          }
          Array.from(n.attributes).forEach(function (a) {
            const name = a.name.toLowerCase();
            if (name === 'href' || name === 'src' || name === 'alt' || name === 'title' || name === 'colspan' || name === 'rowspan' || name === 'target' || name === 'rel' || name === 'loading' || name === 'referrerpolicy' || name === 'datetime' || name === 'lang' || name === 'dir') return;
            n.removeAttribute(a.name);
          });
        });
        clone.querySelectorAll('p,div,section,span,li,figure,blockquote').forEach(function (n) {
          if (!textOf(n) && !n.querySelector('img,video,picture,table,pre,blockquote')) n.remove();
        });

        const meta = function (sel) { const m = document.querySelector(sel); return m ? (m.getAttribute('content') || '').trim() : ''; };
        let title = textOf(clone.querySelector('h1')) || meta('meta[property="og:title"]') || document.title || 'Article';
        title = title.replace(/\s+[|\-–—·]\s+[^|\-–—·]{1,40}$/, '').trim() || title;
        const bylineEl = best.querySelector('[rel="author"], .byline, .author, [class*="byline"], [class*="author-name"]') || document.querySelector('meta[name="author"]');
        let byline = bylineEl ? (bylineEl.getAttribute && bylineEl.getAttribute('content') ? bylineEl.getAttribute('content') : textOf(bylineEl)) : '';
        if (byline.length > 90) byline = '';
        let site = meta('meta[property="og:site_name"]') || (location.hostname || '').replace(/^www\./, '');
        const words = contentText.split(/\s+/).filter(Boolean).length;
        const minutes = Math.max(1, Math.round(words / 220));
        let hero = absolute(meta('meta[property="og:image"]') || meta('meta[name="twitter:image"]'));
        if (hero && hero.indexOf('data:') === 0) hero = '';
        const parser = document.createElement('div');
        let bodyHtml = clone.innerHTML;
        // Strip any leading duplicate heading that equals the title.
        const firstH1 = clone.querySelector('h1');
        if (firstH1) { const h = firstH1.outerHTML; bodyHtml = bodyHtml.replace(h, ''); }
        const readerCss = [
          'html,body{margin:0!important;padding:0!important;background:#fbfaf7!important;color:#1f2328!important;max-width:none!important;height:auto!important;overflow:auto!important;}',
          'body{-webkit-font-smoothing:antialiased;}',
          '#__search_reader_root{box-sizing:border-box;max-width:var(--r-width,740px);margin:0 auto;padding:64px 28px 110px;font-family:Georgia,"Iowan Old Style","Palatino Linotype","Book Antiqua",serif;}',
          '#__search_reader_root .__r-meta{font-family:"Segoe UI",system-ui,sans-serif;font-size:13px;color:#6b6f76;display:flex;gap:10px;flex-wrap:wrap;align-items:center;letter-spacing:.01em;margin:0 0 18px;}',
          '#__search_reader_root .__r-dot{width:3px;height:3px;border-radius:50%;background:#a0a4aa;display:inline-block;}',
          '#__search_reader_root h1{font-size:clamp(30px,5vw,44px);line-height:1.12;letter-spacing:-.02em;font-weight:700;margin:0 0 26px;color:#15171a;}',
          '#__search_reader_root .__r-hero{width:100%;height:auto;max-height:520px;object-fit:cover;border-radius:10px;margin:0 0 30px;display:block;}',
          '#__search_reader_root p{font-size:var(--r-size,20px);line-height:1.7;margin:0 0 1.15em;}',
          '#__search_reader_root h2{font-size:28px;line-height:1.2;margin:1.6em 0 .5em;}',
          '#__search_reader_root h3{font-size:22px;line-height:1.3;margin:1.4em 0 .45em;}',
          '#__search_reader_root a{color:#1a56b0;text-decoration:underline;text-decoration-thickness:1px;text-underline-offset:2px;}',
          '#__search_reader_root img{max-width:100%;height:auto;border-radius:8px;display:block;margin:1.4em auto;}',
          '#__search_reader_root figure{margin:1.4em 0;}',
          '#__search_reader_root figcaption{font-family:"Segoe UI",system-ui,sans-serif;font-size:13px;color:#6b6f76;text-align:center;margin-top:8px;}',
          '#__search_reader_root blockquote{margin:1.6em 0;padding:2px 0 2px 22px;border-left:3px solid #d9d6cf;color:#44484e;font-style:italic;}',
          '#__search_reader_root pre{font-family:Consolas,monospace;font-size:14px;line-height:1.55;background:#f0eee9;padding:16px 18px;border-radius:8px;overflow:auto;}',
          '#__search_reader_root code{font-family:Consolas,monospace;font-size:.85em;background:#f0eee9;padding:1px 4px;border-radius:4px;}',
          '#__search_reader_root pre code{background:none;padding:0;}',
          '#__search_reader_root ul,#__search_reader_root ol{padding-left:1.3em;margin:0 0 1.2em;font-size:var(--r-size,20px);line-height:1.65;}',
          '#__search_reader_root table{border-collapse:collapse;width:100%;font-family:"Segoe UI",sans-serif;font-size:14px;margin:1.4em 0;}',
          '#__search_reader_root td,#__search_reader_root th{border:1px solid #ddd9d1;padding:8px 10px;text-align:left;}',
          '#__search_reader_root .__r-foot{font-family:"Segoe UI",system-ui,sans-serif;font-size:13px;color:#6b6f76;margin-top:44px;padding-top:18px;border-top:1px solid #e4e0d8;}',
          '#__search_reader_root .__r-foot a{color:inherit;}',
          '@media (prefers-color-scheme:dark){html,body{background:#17181a!important;color:#e8e6e1!important;}#__search_reader_root h1{color:#f3f1ec;}#__search_reader_root a{color:#86b6ff;}#__search_reader_root blockquote{color:#bcb9b1;border-color:#3a3b40;}#__search_reader_root pre,#__search_reader_root code{background:#23252a;}#__search_reader_root td,#__search_reader_root th{border-color:#35373d;}#__search_reader_root .__r-foot{border-color:#33353a;}}',
          '@media (max-width:640px){#__search_reader_root{padding:40px 20px 80px;}#__search_reader_root p{font-size:calc(var(--r-size,20px) - 2px);}}'
        ].join('\n');
        const parts = [];
        parts.push('<article id="__search_reader_root">');
        parts.push('<div class="__r-meta"><span>' + esc(site) + '</span>' + (byline ? '<span class="__r-dot"></span><span>' + esc(byline) + '</span>' : '') + '<span class="__r-dot"></span><span>' + minutes + ' min read</span></div>');
        parts.push('<h1>' + esc(title) + '</h1>');
        if (hero) parts.push('<img class="__r-hero" src="' + esc(hero) + '" alt="" referrerpolicy="no-referrer">');
        parts.push('<div class="__r-body">' + bodyHtml + '</div>');
        parts.push('<div class="__r-foot">Reading mode · <a href="' + esc(location.href) + '" rel="noreferrer">View the original page on ' + esc((location.hostname || '').replace(/^www\./, '')) + '</a></div>');
        parts.push('</article>');
        while (document.head.firstChild) document.head.removeChild(document.head.firstChild);
        while (document.body.firstChild) document.body.removeChild(document.body.firstChild);
        const charset = document.createElement('meta'); charset.setAttribute('charset', 'utf-8'); document.head.appendChild(charset);
        const vp = document.createElement('meta'); vp.setAttribute('name', 'viewport'); vp.setAttribute('content', 'width=device-width,initial-scale=1'); document.head.appendChild(vp);
        document.head.appendChild(document.createElement('title')).textContent = title;
        const style = document.createElement('style'); style.id = '__search_reader_style'; style.textContent = readerCss; document.head.appendChild(style);
        const holder = document.createElement('div'); holder.innerHTML = parts.join('');
        while (holder.firstChild) document.body.appendChild(holder.firstChild);
        document.title = title;
        window.scrollTo(0, 0);
        send({ type: 'reader', ok: true });
      } catch (e) {
        send({ type: 'reader', ok: false, error: String(e && e.message || e) });
      }
    };
  } catch (e) {
    // A page should never be broken by our helpers; fail silently if the
    // environment is unusual.
  }
})();"##;

/// Push the full set of hidden selectors for this site into the live page and
/// apply them now.
pub fn hidden_sync_script(selectors: &[String]) -> String {
    let json = serde_json::to_string(selectors).unwrap_or_else(|_| "[]".into());
    format!("window.__searchHiddenSync && window.__searchHiddenSync({json});")
}

pub fn ads_script(on: bool) -> String {
    format!(
        "window.__searchSetAds && window.__searchSetAds({});",
        if on { "true" } else { "false" }
    )
}

/// The music bridge, installed once per page: it exposes the player's controls
/// and, while asked, sends the sound's spectrum back to the app.
pub fn music_bridge_script() -> String {
    r##"(function(){
  if (window.__searchMusic) return;
  const send = (m) => { try { window.chrome.webview.postMessage(JSON.stringify(m)); } catch (e) {} };
  const video = () => document.querySelector('video.html5-main-video') || document.querySelector('video');
  let ctx = null, analyser = null, data = null, timer = null;
  const hook = () => {
    const v = video();
    if (!v) return false;
    try {
      if (!ctx) ctx = new (window.AudioContext || window.webkitAudioContext)();
      if (!analyser) {
        let source = null;
        // Taking the stream leaves the page's own audio untouched.
        try {
          const stream = v.captureStream ? v.captureStream() : null;
          if (stream && stream.getAudioTracks().length) source = ctx.createMediaStreamSource(stream);
        } catch (e) {}
        if (!source) {
          try {
            source = ctx.createMediaElementSource(v);
            source.connect(ctx.destination);
          } catch (e) {
            send({ type: 'music-error', error: 'the player refuses audio capture' });
            return true;
          }
        }
        analyser = ctx.createAnalyser();
        analyser.fftSize = 256;
        analyser.smoothingTimeConstant = 0.8;
        source.connect(analyser);
        data = new Uint8Array(analyser.frequencyBinCount);
      }
      if (ctx.state === 'suspended') ctx.resume();
      return true;
    } catch (e) {
      send({ type: 'music-error', error: String(e) });
      return true;
    }
  };
  // A small INZONE player card over the page, for watching while you listen.
  let card = null, cardRaf = null;
  const syncCard = () => {
    if (!card) return;
    const v = video();
    if (!v) return;
    const rate = card.querySelector('[data-rate]');
    const play = card.querySelector('[data-play]');
    if (rate) rate.textContent = v.playbackRate + '×';
    if (play) play.textContent = v.paused ? 'play' : 'pause';
  };
  const cardLoop = () => {
    cardRaf = requestAnimationFrame(cardLoop);
    const canvas = card && card.querySelector('canvas');
    if (!canvas || !analyser || !data) return;
    analyser.getByteFrequencyData(data);
    const g = canvas.getContext('2d');
    const w = canvas.width, h = canvas.height;
    g.clearRect(0, 0, w, h);
    const n = 48, slot = w / n;
    g.fillStyle = 'rgba(137,180,250,.85)';
    for (let i = 0; i < n; i++) {
      const v = Math.pow(data[i] / 255, 0.8);
      const bh = Math.max(1, v * (h - 6));
      g.fillRect(i * slot + 1, h - 3 - bh, Math.max(1, slot - 2), bh);
    }
    syncCard();
  };
  const buildCard = () => {
    if (card) return card;
    card = document.createElement('div');
    card.style.cssText = 'position:fixed;right:16px;bottom:16px;width:288px;z-index:2147483647;background:#181825;border:1px solid #313244;border-radius:12px;padding:12px;color:#cdd6f4;font:12px/1.4 "Segoe UI",system-ui,sans-serif;box-shadow:0 12px 32px rgba(0,0,0,.5)';
    const button = 'flex:1;background:#313244;border:0;border-radius:6px;color:#cdd6f4;padding:5px 0;cursor:pointer;font:11px/1.2 "Segoe UI",sans-serif';
    card.innerHTML =
      '<div style="display:flex;align-items:center;gap:8px;margin-bottom:8px">' +
        '<span style="font-weight:600;letter-spacing:1.5px">INZONE</span>' +
        '<span style="color:#6c7086;flex:1;font-family:Consolas,monospace;font-size:11px">music</span>' +
        '<button data-close style="all:unset;cursor:pointer;color:#6c7086;padding:2px 6px">×</button>' +
      '</div>' +
      '<canvas width="264" height="64" style="display:block;width:100%;background:#11111b;border-radius:8px"></canvas>' +
      '<div style="display:flex;gap:6px;margin-top:8px">' +
        '<button data-play style="' + button + '">pause</button>' +
        '<button data-rate style="' + button + '">1×</button>' +
        '<button data-down style="' + button + '">−</button>' +
        '<button data-up style="' + button + '">+</button>' +
      '</div>';
    document.documentElement.appendChild(card);
    const q = (s) => card.querySelector(s);
    q('[data-close]').onclick = () => window.__searchMusic.card(false);
    q('[data-play]').onclick = () => window.__searchMusic.toggle();
    q('[data-rate]').onclick = () => { const v = video(); if (v) window.__searchMusic.rate(v.playbackRate + 0.25); };
    q('[data-down]').onclick = () => { const v = video(); if (v) window.__searchMusic.volume(v.volume - 0.1); };
    q('[data-up]').onclick = () => { const v = video(); if (v) window.__searchMusic.volume(v.volume + 0.1); };
    return card;
  };
  window.__searchMusic = {
    on(on) {
      if (timer) { clearInterval(timer); timer = null; }
      if (!on) return;
      hook();
      timer = setInterval(() => {
        if (!analyser && !hook()) return;
        if (!analyser) return;
        analyser.getByteFrequencyData(data);
        send({ type: 'music', bars: Array.prototype.slice.call(data, 0, 48) });
      }, 110);
    },
    card(on) {
      try {
        if (!on) {
          if (card) { card.remove(); card = null; }
          if (cardRaf) { cancelAnimationFrame(cardRaf); cardRaf = null; }
          send({ type: 'music-card', on: false });
          return;
        }
        hook();
        buildCard();
        syncCard();
        if (!cardRaf) cardLoop();
        send({ type: 'music-card', on: true });
      } catch (e) { send({ type: 'music-error', error: 'card: ' + e }); }
    },
    state() {
      const v = video();
      if (!v) return;
      send({ type: 'music-state', paused: v.paused, rate: v.playbackRate, volume: v.volume, muted: v.muted });
    },
    toggle() {
      const v = video();
      if (!v) return;
      if (v.paused) v.play(); else v.pause();
      this.state();
    },
    rate(r) {
      const v = video();
      if (!v) return;
      v.playbackRate = Math.max(0.25, Math.min(2, r));
      this.state();
    },
    volume(x) {
      const v = video();
      if (!v) return;
      v.muted = x <= 0;
      v.volume = Math.max(0, Math.min(1, x));
      this.state();
    }
  };
})();"##
    .to_string()
}

/// Start or stop the spectrum stream.
pub fn music_on_script(on: bool) -> String {
    format!(
        "window.__searchMusic && window.__searchMusic.on({});",
        if on { "true" } else { "false" }
    )
}

/// Show or hide the INZONE player card inside the page.
pub fn music_card_script(on: bool) -> String {
    format!(
        "window.__searchMusic && window.__searchMusic.card({});",
        if on { "true" } else { "false" }
    )
}

pub fn music_toggle_script() -> String {
    "window.__searchMusic && window.__searchMusic.toggle();".to_string()
}

pub fn music_rate_script(rate: f32) -> String {
    format!("window.__searchMusic && window.__searchMusic.rate({rate});")
}

pub fn music_volume_script(volume: f32) -> String {
    format!("window.__searchMusic && window.__searchMusic.volume({volume});")
}

pub fn music_state_script() -> String {
    "window.__searchMusic && window.__searchMusic.state();".to_string()
}

/// WebMCP: the `navigator.modelContext` a page uses to offer its tools to an
/// agent. Installed in every page; the tools are announced to the app, which
/// hands them to the MCP server.
pub fn webmcp_shim_script() -> String {
    r##"(function(){
  if (navigator.modelContext) return;
  const tools = new Map();
  const send = (m) => { try { window.chrome.webview.postMessage(JSON.stringify(m)); } catch (e) {} };
  const publish = () => send({
    type: 'webmcp-tools',
    tools: Array.from(tools.values()).map((t) => ({
      name: t.name,
      description: t.description || '',
      inputSchema: t.inputSchema || { type: 'object' },
    })),
  });
  const check = (tool) => {
    if (!tool || typeof tool.name !== 'string' || !/^[A-Za-z0-9_-]{1,64}$/.test(tool.name)) throw new TypeError('tool name must be 1-64 letters, digits, _ or -');
    if (typeof tool.execute !== 'function') throw new TypeError('tool.execute must be a function');
    return tool;
  };
  const api = {
    provideContext(context) {
      tools.clear();
      for (const tool of (context && context.tools) || []) { const t = check(tool); tools.set(t.name, t); }
      publish();
    },
    registerTool(tool) { const t = check(tool); tools.set(t.name, t); publish(); },
    unregisterTool(name) { tools.delete(name); publish(); },
  };
  try { Object.defineProperty(navigator, 'modelContext', { value: api, configurable: true }); } catch (e) {}
  window.__webmcp = {
    run(id, name, argsJson) {
      const done = (payload) => send(Object.assign({ type: 'webmcp-result', id: id }, payload));
      const tool = tools.get(name);
      if (!tool) { done({ ok: false, error: 'no such tool' }); return; }
      let args = {};
      try { args = JSON.parse(argsJson || '{}'); } catch (e) {}
      const client = { requestUserInteraction: (fn) => Promise.resolve().then(fn) };
      Promise.resolve(tool.execute(args, client)).then(
        (result) => done({ ok: true, result: result === undefined ? null : result }),
        (error) => done({ ok: false, error: String((error && error.message) || error) })
      );
    }
  };
})();"##
    .to_string()
}

/// YouTube's player ads are not requests the filter engine can refuse: the
/// player asks for them itself. This installs once per page and does what it
/// can from outside - hides the ad shelves, clicks Skip, and runs the ad
/// video to its end.
pub fn youtube_script() -> String {
    r##"(function(){
  if (window.__searchYtOn) return;
  window.__searchYtOn = true;
  const css = 'ytd-display-ad-renderer,ytd-promoted-sparkles-web-renderer,ytd-ad-slot-renderer,ytd-in-feed-ad-layout-renderer,#masthead-ad,#player-ads,.ytp-ad-overlay-container,.ytp-ad-image-overlay,.ytd-action-companion-ad-renderer{display:none !important;}';
  const add = () => {
    if (!document.head || document.getElementById('__search_yt_style')) return;
    const s = document.createElement('style');
    s.id = '__search_yt_style';
    s.textContent = css;
    document.head.appendChild(s);
  };
  add();
  setInterval(() => {
    add();
    const player = document.querySelector('#movie_player, .html5-video-player');
    if (player && player.classList.contains('ad-showing')) {
      const video = player.querySelector('video');
      if (video) {
        try {
          video.muted = true;
          const d = video.duration;
          if (isFinite(d) && d > 0) video.currentTime = d; else video.currentTime += 10;
        } catch (e) {}
      }
      for (const b of player.querySelectorAll('.ytp-ad-skip-button, .ytp-skip-ad-button, .ytp-ad-skip-button-modern')) b.click();
    }
    for (const b of document.querySelectorAll('.ytp-ad-overlay-close-button')) b.click();
  }, 500);
})();"##
    .to_string()
}

/// The same for YouTube, run at document start (before the page's own code):
/// ad data is pruned out of player responses as they are parsed, so the first
/// play has no ad to skip, and the player's ads are hidden as they appear.
pub fn youtube_bootstrap_script() -> String {
    r##"(function(){
  const host = location.hostname;
  if (host !== 'youtube.com' && !host.endsWith('.youtube.com')) return;
  if (window.__searchYtOn) return;
  window.__searchYtOn = true;
  const adKeys = ['adPlacements', 'playerAds', 'adSlots', 'adBreakHeartbeatParams'];
  const prune = (o) => {
    if (!o || typeof o !== 'object') return;
    for (const k of adKeys) { try { delete o[k] } catch (e) {} }
    if (o.playerResponse && typeof o.playerResponse === 'object') {
      for (const k of adKeys) { try { delete o.playerResponse[k] } catch (e) {} }
    }
  };
  try {
    const parse = JSON.parse;
    JSON.parse = function (...args) {
      const out = parse.apply(this, args);
      try { prune(out) } catch (e) {}
      return out;
    };
  } catch (e) {}
  try {
    const fetch_ = window.fetch;
    window.fetch = function (...args) {
      const answer = fetch_.apply(this, args);
      const url = typeof args[0] === 'string' ? args[0] : (args[0] && args[0].url) || '';
      if (url.indexOf('/youtubei/v1/') === -1) return answer;
      return answer.then((resp) => {
        try {
          return new Proxy(resp, {
            get(target, prop) {
              if (prop === 'json') return async () => { const data = await target.clone().json(); try { prune(data) } catch (e) {} return data; };
              const value = target[prop];
              return typeof value === 'function' ? value.bind(target) : value;
            },
          });
        } catch (e) { return resp; }
      });
    };
  } catch (e) {}
  const css = 'ytd-display-ad-renderer,ytd-promoted-sparkles-web-renderer,ytd-ad-slot-renderer,ytd-in-feed-ad-layout-renderer,#masthead-ad,#player-ads,.ytp-ad-overlay-container,.ytp-ad-image-overlay,.ytd-action-companion-ad-renderer{display:none !important;}';
  const add = () => {
    if (!document.head || document.getElementById('__search_yt_style')) return;
    const s = document.createElement('style');
    s.id = '__search_yt_style';
    s.textContent = css;
    document.head.appendChild(s);
  };
  add();
  setInterval(() => {
    add();
    const player = document.querySelector('#movie_player, .html5-video-player');
    if (player && player.classList.contains('ad-showing')) {
      const video = player.querySelector('video');
      if (video) {
        try {
          video.muted = true;
          const d = video.duration;
          if (isFinite(d) && d > 0) video.currentTime = d; else video.currentTime += 10;
        } catch (e) {}
      }
      for (const b of player.querySelectorAll('.ytp-ad-skip-button, .ytp-skip-ad-button, .ytp-ad-skip-button-modern')) b.click();
    }
    for (const b of document.querySelectorAll('.ytp-ad-overlay-close-button')) b.click();
  }, 500);
})();"##
    .to_string()
}

pub fn find_run_script(query: &str) -> String {
    let json = json!(query);
    format!("window.__searchFindRun && window.__searchFindRun({json});")
}

pub fn find_step_script(delta: i32) -> String {
    format!("window.__searchFindStep && window.__searchFindStep({delta});")
}

pub fn find_clear_script() -> String {
    "window.__searchFindClear && window.__searchFindClear();".to_string()
}

/// Float the page's video. Called from egui it may lack the user activation
/// Chromium wants, in which case the page reports the failure back.
pub fn float_video_script() -> String {
    "window.__searchFloatVideo && window.__searchFloatVideo();".to_string()
}

pub fn hide_start_script() -> String {
    "window.__searchHideStart && window.__searchHideStart();".to_string()
}

pub fn hide_cancel_script() -> String {
    "window.__searchHideCancel && window.__searchHideCancel();".to_string()
}

pub fn reader_script() -> String {
    "window.__searchReader && window.__searchReader();".to_string()
}

/// Set reading mode's column width and text size on the article already open.
pub fn reader_tune_script(width: u32, size: u32) -> String {
    format!(
        "(function(){{var r=document.getElementById('__search_reader_root');if(!r)return;r.style.setProperty('--r-width','{width}px');r.style.setProperty('--r-size','{size}px');}})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_script_carries_state_and_balanced_wrapper() {
        let js = init_script(true, &["example.com".into(), "shop.test".into()], &["ctrl+l".into(), "ctrl+shift+p".into()], "ctrl+shift+p");
        assert!(js.contains("const AD_GLOBAL = true;"));
        assert!(js.contains("\"example.com\""));
        assert!(js.contains("__searchFindRun"));
        assert!(js.contains("__searchReader"));
        assert!(js.contains("var(--r-width,740px)"), "reading width is a variable");
        assert!(js.contains("var(--r-size,20px)"), "reading text is a variable");
        assert!(reader_tune_script(900, 23).contains("900px"));
        assert!(reader_tune_script(900, 23).contains("23px"));
        assert!(js.ends_with("})();"));
        assert!(!js.contains("__AD_GLOBAL__"));
        let off = init_script(false, &[], &[], "");
        assert!(off.contains("const AD_GLOBAL = false;"));
        assert!(off.contains("const PAUSED_SITES = [];"));
    }

    #[test]
    fn helper_scripts_escape_quotes() {
        let s = hidden_sync_script(&["div#a\"b".into(), "p.x".into()]);
        assert!(s.contains(r#"div#a\"b"#));
        let f = find_run_script("a \"quoted\" word");
        assert!(f.contains(r#"a \"quoted\" word"#));
        assert_eq!(ads_script(true), "window.__searchSetAds && window.__searchSetAds(true);");
        assert!(find_step_script(-1).contains("(-1)"));
    }

    #[test]
    fn ad_selectors_are_not_overly_broad() {
        assert!(!AD_SELECTORS.contains(&".ad"));
        assert!(AD_SELECTORS.contains(&".adsbygoogle"));
    }

    /// Every script Search hands to a page must at least parse. Uses node when
    /// it is installed and stays quiet when it isn't.
    #[test]
    fn injected_scripts_are_valid_javascript() {
        let scripts = [
            init_script(true, &["example.com".into(), "shop.test".into()], &["ctrl+l".into(), "ctrl+shift+p".into()], "ctrl+shift+p"),
            init_script(false, &[], &[], ""),
            hidden_sync_script(&["div.ad".into(), "a\"b".into()]),
            ads_script(true),
            ads_script(false),
            find_run_script("panda \"x\" \\ back"),
            find_step_script(-1),
            find_clear_script(),
            hide_start_script(),
            hide_cancel_script(),
            reader_script(),
            reader_tune_script(740, 20),
            youtube_script(),
            youtube_bootstrap_script(),
            music_bridge_script(),
            music_on_script(true),
            music_card_script(true),
            music_toggle_script(),
            music_rate_script(1.25),
            music_volume_script(0.5),
            music_state_script(),
            webmcp_shim_script(),
            float_video_script(),

            combos_script(&["ctrl+l".to_string()], "ctrl+shift+p"),
        ];
        let dir = std::env::temp_dir().join(format!("inzone-js-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut checked = 0;
        for (i, script) in scripts.iter().enumerate() {
            let path = dir.join(format!("script-{i}.js"));
            std::fs::write(&path, script).unwrap();
            let out = match std::process::Command::new("node")
                .arg("--check")
                .arg(&path)
                .output()
            {
                Ok(out) => out,
                Err(_) => {
                    let _ = std::fs::remove_dir_all(&dir);
                    return; // node isn't installed; nothing to check against.
                }
            };
            assert!(
                out.status.success(),
                "script {i} doesn't parse:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            checked += 1;
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(checked, scripts.len());
    }
}
