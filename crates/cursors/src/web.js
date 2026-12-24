// The studio's cursors over a web page (`for_web`). The one the page asks for is
// read with nothing of ours on the element, then ours of the same name is put on
// it alone and taken off as the pointer leaves it.
(() => {
  const ours = __CURSORS__;
  let on = null, was = ['', ''], asked = '';
  const off = () => {
    if (!on) return;
    on.style.setProperty('cursor', ...was);
    if (!on.getAttribute('style')) on.removeAttribute('style');
    on = null;
  };
  // What a browser makes of `auto`: words can be chosen, and the rest is a page.
  const meant = (el, x, y) => {
    if (asked !== 'auto') return asked;
    if (el.closest('a[href], area[href]')) return 'pointer';
    if (el.matches('textarea, input:not([type]), input[type=text], input[type=search], input[type=url], input[type=email], input[type=number], input[type=password], input[type=tel]') || el.isContentEditable) return 'text';
    if (el.closest('button, select, input') || getComputedStyle(el).webkitUserSelect === 'none') return 'default';
    const at = document.caretRangeFromPoint && document.caretRangeFromPoint(x, y);
    if (!at || at.startContainer.nodeType !== 3 || !el.contains(at.startContainer)) return 'default';
    const words = document.createRange();
    words.selectNodeContents(at.startContainer);
    return [...words.getClientRects()].some((r) => x >= r.left - 2 && x <= r.right + 2 && y >= r.top && y <= r.bottom) ? 'text' : 'default';
  };
  addEventListener('mousemove', (e) => {
    const el = e.target;
    if (!(el instanceof Element) || !el.style) return off();
    if (el !== on) {
      off();
      asked = getComputedStyle(el).cursor;
      if (asked !== 'auto' && !ours[asked]) return;
      on = el;
      was = [el.style.getPropertyValue('cursor'), el.style.getPropertyPriority('cursor')];
    }
    // One the studio leaves to the system (the arrow) is asked for by name.
    const want = meant(el, e.clientX, e.clientY), now = ours[want] || want;
    el.style.setProperty('cursor', now, 'important');
  }, { capture: true, passive: true });
  document.addEventListener('mouseleave', off, true);
})();
