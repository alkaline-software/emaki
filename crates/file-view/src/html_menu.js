// A right click in the page: the word under it is selected, as in every
// file here, and the app is told what is there and draws the menu. A page
// that has a menu of its own keeps it: it says so by `preventDefault`.
(() => {
  const tell = (said) => {
    const text = JSON.stringify(said);
    const mac = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ipc;
    if (mac) mac.postMessage(text);
    else if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage(text);
  };

  const inside = (r, x, y) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;

  const pickWord = (x, y, link) => {
    const chosen = getSelection();
    if (!chosen) return;
    for (let i = 0; i < chosen.rangeCount; i++) {
      const range = chosen.getRangeAt(i);
      if (!range.collapsed && [...range.getClientRects()].some((r) => inside(r, x, y))) return;
    }
    const range = document.createRange();
    if (link) {
      range.selectNodeContents(link);
    } else {
      chosen.removeAllRanges();
      let node, at;
      if (document.caretPositionFromPoint) {
        const p = document.caretPositionFromPoint(x, y);
        if (p) [node, at] = [p.offsetNode, p.offset];
      } else if (document.caretRangeFromPoint) {
        const p = document.caretRangeFromPoint(x, y);
        if (p) [node, at] = [p.startContainer, p.startOffset];
      }
      if (!node || node.nodeType !== Node.TEXT_NODE) return;
      const words = new Intl.Segmenter(undefined, { granularity: "word" }).segment(node.data);
      // Past a letter's middle the place is the letter's end.
      const word = [at, at - 1].map((n) => (n >= 0 && n < node.data.length ? words.containing(n) : null)).find((w) => {
        if (!w || !w.segment.trim()) return false;
        range.setStart(node, w.index);
        range.setEnd(node, w.index + w.segment.length);
        return [...range.getClientRects()].some((r) => inside(r, x, y));
      });
      if (!word) return;
    }
    chosen.removeAllRanges();
    chosen.addRange(range);
  };

  addEventListener(
    "contextmenu",
    (e) => {
      const stop = e.preventDefault.bind(e);
      let own = false;
      e.preventDefault = () => { own = true; stop(); };
      stop();
      const el = e.composedPath().find((n) => n instanceof Element);
      const [x, y] = [e.clientX, e.clientY];
      setTimeout(() => {
        if (own || !el) return;
        const field = el.closest("input, textarea, [contenteditable]");
        const link = el.closest("a[href]");
        const image = el.closest("img");
        if (!field) pickWord(x, y, link);
        let words = String(getSelection() || "");
        if (field && typeof field.value === "string") {
          words = field.type === "password" ? "" : field.value.slice(field.selectionStart || 0, field.selectionEnd || 0);
        }
        // In a frame of the page's, its own place in it as well.
        let [left, top] = [x, y];
        for (let w = window; w !== w.top; w = w.parent) {
          let frame = null;
          try { frame = w.frameElement; } catch (_) {}
          if (!frame) return;
          const r = frame.getBoundingClientRect();
          left += r.left;
          top += r.top;
        }
        tell({ menu: true, x: left, y: top, words, link: link ? link.href : "", name: link ? link.textContent : "", image: image ? image.currentSrc || image.src : "", writes: !!field && !field.disabled && !field.readOnly });
      }, 0);
    },
    true,
  );
})();
