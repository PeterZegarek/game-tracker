// Dragging a box to another place or shelf. The page does all of it: the box
// follows the mouse, the others slide aside to show where it lands, and Rust
// hears about it once, when it's dropped. Shelves are never redrawn during a
// drag, so nothing moves out from under the mouse or gets stuck.
if (!window.gtDrag) {
  window.gtDrag = true;
  const START = 6, EDGE = 90, SLIDE_MS = 170; // pixels before a press is a drag, scroll zone, slide time
  const root = document.documentElement;
  const still = () => !!document.querySelector('.page.still') || matchMedia('(prefers-reduced-motion: reduce)').matches;
  const hole = document.head.appendChild(document.createElement('style'));
  let press = null, drag = null;

  // Where everything stands, in the scrolled page's own coordinates, with the
  // dragged box taken out and the space it leaves closed up.
  function survey(d) {
    const sy = d.scroller.scrollTop, zones = [];
    for (const el of d.area.querySelectorAll('[data-drop]')) {
      const r = el.getBoundingClientRect();
      if (!r.height) continue;
      const zone = { el, name: el.dataset.drop, left: r.left, right: r.right, top: r.top + sy, bottom: r.bottom + sy, boxes: [], rows: [], from: -1 };
      for (const board of el.querySelectorAll('.bd')) {
        const line = board.querySelector('.line'), b = board.getBoundingClientRect(), l = line.getBoundingClientRect(), pad = getComputedStyle(line);
        const row = { bottom: b.bottom + sy, floor: l.bottom + sy, left: l.left + parseFloat(pad.paddingLeft), right: l.right - parseFloat(pad.paddingRight), first: zone.boxes.length, boxes: [] };
        const lights = board.querySelector('.gl').children;
        let x = row.left;
        [...line.querySelectorAll('[data-box]')].forEach((box, i) => {
          if (box === d.box) { zone.from = zone.boxes.length; return; }
          const gap = parseFloat(box.style.marginRight) || 0;
          const item = { el: box, light: lights[i], id: +box.dataset.box, was: row.left + box.offsetLeft - parseFloat(pad.paddingLeft), x, w: box.offsetWidth, h: box.offsetHeight, gap, dx: 0 };
          x += item.w + gap;
          row.boxes.push(item);
          zone.boxes.push(item);
        });
        row.end = x;
        zone.rows.push(row);
      }
      zones.push(zone);
    }
    return zones;
  }

  // The shelf and place under the mouse, or null when it's over neither.
  function target(d) {
    const y = d.y + d.scroller.scrollTop;
    const zone = d.zones.find((z) => y >= z.top && y < z.bottom && d.x >= z.left && d.x < z.right);
    if (!zone) return null;
    const row = zone.rows.find((r) => y < r.bottom) ?? zone.rows.at(-1);
    if (!row) return { zone, row: null, index: 0 };
    return { zone, row, index: row.first + row.boxes.filter((b) => b.x + b.w / 2 < d.x).length };
  }

  // The size it will have there: shelves have different heights.
  function landing(d, at) {
    const near = at.zone.boxes[0], h = near?.h ?? d.h;
    const w = d.front ? d.w + (h - d.h) * .75 : at.zone.from >= 0 ? d.w : d.w + h * .75;
    return { w, h, gap: near?.gap || d.gap || 16 };
  }

  // Slides every box to where it stands with the dragged one at `at`.
  function arrange(d, at) {
    for (const zone of d.zones) for (const row of zone.rows) {
      let open = 0;
      if (at && at.row === row && row.boxes.length) {
        const size = landing(d, at);
        // On a full shelf there's only a sliver: it gets repacked on dropping.
        open = Math.min(size.w + size.gap, Math.max(44, row.right - row.end + size.gap));
      }
      row.boxes.forEach((b, i) => {
        const dx = Math.round(b.x - b.was + (open && row.first + i >= at.index ? open : 0));
        if (dx === b.dx) return;
        b.dx = dx;
        for (const el of [b.el, b.light]) {
          el?.animate([{ transform: `translateX(${dx}px)` }], { duration: still() ? 0 : SLIDE_MS, easing: 'cubic-bezier(.2, .7, .2, 1)', fill: 'forwards', id: 'slide' });
        }
      });
    }
  }

  function begin(e) {
    const { box } = press, r = box.getBoundingClientRect(), area = box.closest('.fin-ov') ?? document.querySelector('.behind');
    const d = drag = {
      box, area, id: +box.dataset.box, x: e.clientX, y: e.clientY,
      scroller: area.matches('.fin-ov') ? area : document.scrollingElement,
      w: box.offsetWidth, h: box.offsetHeight, gap: parseFloat(box.style.marginRight) || 0, front: box.classList.contains('k'),
      dx: press.x - r.left, dy: press.y - r.top,
    };
    const hand = d.hand = box.cloneNode(true);
    hand.removeAttribute('data-box');
    hand.classList.remove('want', 'up');
    hand.classList.add('hand');
    hand.style.left = `${r.left}px`;
    hand.style.top = `${r.top}px`;
    d.left = r.left;
    d.top = r.top;
    for (const img of hand.querySelectorAll('img')) { img.loading = 'eager'; img.decoding = 'sync'; }
    root.classList.add('dragging');
    d.zones = survey(d);
    d.home = d.zones.find((z) => z.from >= 0);
    document.querySelector('.page').append(hand);
    hole.textContent = `.behind [data-box="${d.id}"], .fin-ov [data-box="${d.id}"] { visibility: hidden !important; } [data-box="${d.id}"] * { visibility: hidden !important; }`;
    try { box.setPointerCapture(e.pointerId); } catch {}
    follow();
  }

  function aim(d) {
    let at = target(d);
    // Over nothing, or over the shelf it's playing on: it goes back where it was.
    const home = d.home && { zone: d.home, row: d.home.rows.findLast((r) => r.first <= d.home.from), index: d.home.from };
    d.at = at;
    const key = at && `${at.zone.name}/${at.zone.rows.indexOf(at.row)}/${at.index}`;
    if (key === d.key) return;
    d.key = key;
    arrange(d, at ?? home);
    for (const z of d.zones) z.el.toggleAttribute('data-aim', z === at?.zone);
  }

  // Once per frame: move the box, scroll near the top and bottom, take aim.
  function follow() {
    const d = drag;
    if (!d) return;
    d.hand.style.transform = `translate(${d.x - d.left - d.dx}px, ${d.y - d.top - d.dy}px) rotate(1.5deg) scale(1.03)`;
    const up = EDGE - d.y, down = d.y - (innerHeight - EDGE);
    if (up > 0 || down > 0) d.scroller.scrollTop += up > 0 ? -Math.min(up, EDGE) / 5 : Math.min(down, EDGE) / 5;
    aim(d);
    d.frame = requestAnimationFrame(follow);
  }

  function finish(dropped) {
    const d = drag;
    if (!d) return;
    drag = null;
    cancelAnimationFrame(d.frame);
    aim(d);
    const at = dropped ? d.at : null, same = at && at.zone === d.home && at.index === d.home.from;
    const moved = at && !same && !(at.zone.name === 'playing' && d.box.closest('[data-drop="playing"]'));
    const swallow = (e) => { e.stopPropagation(); e.preventDefault(); };
    // Letting go also counts as a click, which would open the game.
    addEventListener('click', swallow, { capture: true });
    setTimeout(() => removeEventListener('click', swallow, { capture: true }), 0);
    for (const z of d.zones) z.el.removeAttribute('data-aim');

    let cleared = false;
    const clear = () => {
      if (cleared) return;
      cleared = true;
      watch.disconnect();
      for (const z of d.zones) for (const b of z.boxes) for (const el of [b.el, b.light]) el?.getAnimations().forEach((a) => { if (a.id === 'slide') a.cancel(); });
      root.classList.remove('dragging');
    };
    // The moment the shelves are redrawn in the new order, the slides end.
    const watch = new MutationObserver(clear);
    if (moved) {
      watch.observe(d.area, { childList: true, subtree: true });
      dioxus.send([d.id, at.zone.name, at.zone.boxes[at.index]?.id ?? null]);
    } else {
      arrange(d, d.home && { zone: d.home, row: d.home.rows.findLast((r) => r.first <= d.home.from), index: d.home.from });
    }

    // The box in hand glides to its place.
    const now = d.hand.style.transform, sy = d.scroller.scrollTop;
    let to = `translate(0px, ${d.startScroll - sy}px)`;
    if (moved && at.row) {
      const size = landing(d, at), next = at.row.boxes[at.index - at.row.first], x = next ? next.x : at.row.end, floor = at.row.floor - sy;
      const k = d.front ? size.h / d.h : 1;
      if (at.row.boxes.length) to = `translate(${x - d.left}px, ${floor - d.h - d.top}px) scale(${k})`;
    }
    d.hand.style.transformOrigin = '0 100%';
    const glide = d.hand.animate([{ transform: now }, { transform: to }], { duration: still() ? 0 : 150, easing: 'cubic-bezier(.3, 0, .2, 1)', fill: 'forwards' });
    const done = () => {
      const end = () => { clear(); hole.textContent = ''; d.hand.remove(); };
      // Never longer than this, whatever happens to the save.
      if (!moved || cleared) end(); else setTimeout(end, 250);
    };
    glide.finished.then(done, done);
  }

  addEventListener('pointerdown', (e) => {
    const box = e.target.closest?.('[data-drag]');
    if (!box || e.button !== 0 || e.pointerType === 'touch' || drag || hole.textContent) return;
    press = { box, x: e.clientX, y: e.clientY };
  }, true);
  addEventListener('pointermove', (e) => {
    if (drag) { drag.x = e.clientX; drag.y = e.clientY; return; }
    if (!press) return;
    if (!(e.buttons & 1)) { press = null; return; }
    if (Math.hypot(e.clientX - press.x, e.clientY - press.y) >= START) {
      const scroller = press.box.closest('.fin-ov') ?? document.scrollingElement, at = scroller.scrollTop;
      begin(e);
      drag.startScroll = at;
      press = null;
    }
  }, true);
  addEventListener('pointerup', (e) => {
    press = null;
    if (drag) { drag.x = e.clientX; drag.y = e.clientY; finish(true); }
  }, true);
  for (const lost of ['pointercancel', 'blur']) addEventListener(lost, (e) => { if (e.target === window || lost !== 'blur') { press = null; finish(false); } }, true);
  addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && drag) { e.stopPropagation(); e.preventDefault(); finish(false); }
  }, true);
  addEventListener('dragstart', (e) => { if (e.target.closest?.('[data-box]')) e.preventDefault(); }, true);
}
// Stays open, so drops can be sent for as long as the app runs.
await new Promise(() => {});
