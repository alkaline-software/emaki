// What the app asks of a page and a page tells it, besides a right click
// (`html_menu.js`): the words found in it and marked, how many there are and
// which is the one gone to; a pinch, and the wheel with the zoom's key held,
// which are the app's to answer; and that a page has just been read.
(() => {
  const tell = (said) => {
    const text = JSON.stringify(said);
    const mac = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ipc;
    if (mac) mac.postMessage(text);
    else if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage(text);
  };

  // -- larger and smaller

  // Counted as every pane here counts a zoom: in the logarithm of the size.
  const WHEEL = 220;
  const mac = !!(window.webkit && window.webkit.messageHandlers);
  addEventListener(
    "wheel",
    (e) => {
      if (!(mac ? e.metaKey : e.ctrlKey)) return;
      e.preventDefault();
      e.stopPropagation();
      const line = e.deltaMode === 1 ? 20 : e.deltaMode === 2 ? innerHeight : 1;
      if (e.deltaY) tell({ zoom: (-e.deltaY * line) / WHEEL });
    },
    { capture: true, passive: false },
  );
  let last = 1;
  addEventListener("gesturestart", (e) => { e.preventDefault(); last = e.scale || 1; }, { capture: true, passive: false });
  addEventListener(
    "gesturechange",
    (e) => {
      e.preventDefault();
      if (e.scale > 0 && last > 0) tell({ zoom: Math.log(e.scale / last) });
      last = e.scale;
    },
    { capture: true, passive: false },
  );
  addEventListener("gestureend", (e) => e.preventDefault(), { capture: true, passive: false });

  // -- found

  const NOT = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "TEXTAREA", "SELECT", "OPTION", "TITLE"]);
  let words = "";
  let ranges = [];
  let at = 0;
  let sheet = null;
  let marks = null;

  // Both cases of a letter are one, where that keeps its length.
  const fold = (c) => {
    const low = c.toLowerCase();
    return low.length === c.length ? low : c;
  };
  const blank = (c) => /\s/.test(c);

  // The page's words as they read: a run of blanks is one, words in two
  // blocks stand apart, and what does not show is left out.
  const read = () => {
    const seen = new Map();
    const about = (el) => {
      if (!el) return { shows: true, block: null };
      if (!seen.has(el)) {
        const style = getComputedStyle(el);
        const over = about(el.parentElement);
        const shows = over.shows && !NOT.has(el.tagName.toUpperCase()) && style.display !== "none";
        seen.set(el, { shows, hidden: style.visibility !== "visible", block: style.display.startsWith("inline") || style.display === "contents" ? over.block : el });
      }
      return seen.get(el);
    };
    const [text, where] = [[], []];
    let block = null;
    const walk = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
    for (let node = walk.nextNode(); node; node = walk.nextNode()) {
      const here = about(node.parentElement);
      if (!here.shows || here.hidden) continue;
      if (here.block !== block && text.length) {
        text.push("\n");
        where.push(null);
      }
      block = here.block;
      const data = node.data;
      for (let i = 0; i < data.length; i++) {
        const c = blank(data[i]) ? " " : fold(data[i]);
        if (c === " " && (!text.length || text[text.length - 1] === " " || text[text.length - 1] === "\n")) continue;
        text.push(c);
        where.push([node, i]);
      }
    }
    return [text.join(""), where];
  };

  const look = () => {
    ranges = [];
    const asked = [...words].map((c) => (blank(c) ? " " : fold(c))).join("").replace(/ +/g, " ");
    if (!asked.trim()) return;
    const [text, where] = read();
    for (let i = text.indexOf(asked); i >= 0; i = text.indexOf(asked, i + asked.length)) {
      const [from, to] = [where[i], where[i + asked.length - 1]];
      const range = document.createRange();
      range.setStart(from[0], from[1]);
      range.setEnd(to[0], to[1] + 1);
      ranges.push(range);
    }
  };

  const paint = () => {
    if (!window.CSS || !CSS.highlights || typeof Highlight === "undefined") {
      // No marks of its own to be had: the one gone to is selected.
      const chosen = getSelection();
      if (chosen && ranges[at]) {
        chosen.removeAllRanges();
        chosen.addRange(ranges[at]);
      }
      return;
    }
    if (!sheet) {
      sheet = new CSSStyleSheet();
      sheet.replaceSync("::highlight(app-found){background-color:#ffe27a;color:#000}::highlight(app-found-here){background-color:#ff922b;color:#000}");
    }
    if (!document.adoptedStyleSheets.includes(sheet)) document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    // Emptied and filled again: one put in the place of another left what the
    // other had marked on the screen (WebKit).
    if (!marks) {
      marks = [new Highlight(), new Highlight()];
      marks[1].priority = 1;
      CSS.highlights.set("app-found", marks[0]);
      CSS.highlights.set("app-found-here", marks[1]);
    }
    marks.forEach((m) => m.clear());
    ranges.forEach((r, i) => marks[i === at ? 1 : 0].add(r));
  };

  // Where the app's own panes bring a place jumped to (`sight.rs`): a quarter
  // of the way down, and nowhere while it is well in sight.
  const UNDER = 0.25;
  const LOW = 0.8;
  const OVER = 56;
  // What scrolls round a place, the nearest first and the page last.
  const scrollers = (el) => {
    const all = [];
    const page = document.scrollingElement || document.documentElement;
    for (let e = el; e && e !== page && e !== document.body; e = e.parentElement) {
      const style = getComputedStyle(e);
      const goes = (how, more) => /auto|scroll|overlay/.test(how) && more > 1;
      if (goes(style.overflowY, e.scrollHeight - e.clientHeight) || goes(style.overflowX, e.scrollWidth - e.clientWidth)) all.push(e);
    }
    return [...all, page];
  };
  const show = () => {
    const range = ranges[at];
    if (!range) return;
    // What is folded away opens, and is marked where it stands then.
    let opened = false;
    for (let e = range.startContainer.parentElement; e; e = e.parentElement) if (e.tagName === "DETAILS" && !e.open) opened = e.open = true;
    if (opened) paint();
    for (const el of scrollers(range.startContainer.parentElement)) {
      const whole = el === (document.scrollingElement || document.documentElement);
      const box = whole ? { top: 0, left: 0 } : el.getBoundingClientRect();
      const [tall, wide] = whole ? [innerHeight, innerWidth] : [el.clientHeight, el.clientWidth];
      const r = range.getBoundingClientRect();
      const [top, bottom, left, right] = [r.top - box.top, r.bottom - box.top, r.left - box.left, r.right - box.left];
      const seen = top >= Math.min(OVER, tall / 6) && bottom <= Math.max(tall * LOW, tall - 160);
      const aside = left < 0 || right > wide;
      if (!seen || aside) el.scrollBy({ top: seen ? 0 : top - tall * UNDER, left: aside ? left - wide / 3 : 0, behavior: "instant" });
    }
  };

  const said = () => tell({ found: { total: ranges.length, at } });

  Object.defineProperty(window, "__appPage", {
    value: Object.freeze({
      // The words looked for, from the first of them at or under the view's
      // top. The same words again keep the one gone to.
      find(asked) {
        const again = asked === words;
        words = asked;
        look();
        if (!again) {
          at = Math.max(0, ranges.findIndex((r) => r.getBoundingClientRect().bottom > 0));
        }
        at = Math.min(at, Math.max(0, ranges.length - 1));
        paint();
        if (!again) show();
        said();
      },
      step(by) {
        // A page's own scripts may have changed it since.
        if (ranges.some((r) => r.collapsed || !r.startContainer.isConnected)) look();
        if (ranges.length) at = (((Math.min(at, ranges.length - 1) + by) % ranges.length) + ranges.length) % ranges.length;
        paint();
        show();
        said();
      },
      clear() {
        [words, ranges, at] = ["", [], 0];
        if (marks) marks.forEach((m) => m.clear());
      },
    }),
  });

  if (document.readyState === "loading") addEventListener("DOMContentLoaded", () => tell({ ready: true }), { once: true });
  else tell({ ready: true });
})();
