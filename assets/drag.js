// Dragging a box to another place or shelf. The page does all of it: a small
// copy follows the mouse, a darkened one stands exactly where the game would
// land, and Rust hears about it once, when it's dropped. Rust's own shelves are
// never touched. The ones a drag passes over are swapped for a stand-in drawn
// here, so nothing moves out from under the mouse or gets stuck.
if (!window.gtDrag) {
  window.gtDrag = true;
  const START = 6, EDGE = 90, STICKY = 8; // pixels: press becomes a drag, scroll zone, pull of the current spot
  const HAND = .62, HAND_H = 190, SIDE_GAP = 5;
  const STAR = '<svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true"><path fill="#3d2500" d="M12 1.8l3.1 6.6 7.1.9-5.2 5 1.3 7.2L12 18l-6.3 3.5L7 14.3l-5.2-5 7.1-.9z"/></svg>';
  const root = document.documentElement;
  const still = () => !!document.querySelector('.page.still') || matchMedia('(prefers-reduced-motion: reduce)').matches;
  const hole = document.head.appendChild(document.createElement('style'));
  const nth = (n) => n + (['th', 'st', 'nd', 'rd'][n % 100 > 10 && n % 100 < 14 ? 0 : n % 10] || 'th');
  const node = (tag, cls, ...inside) => { const n = document.createElement(tag); n.className = cls; n.append(...inside); return n; };
  let press = null, drag = null;

  // ---- Boxes ----

  // What it takes to draw a game's box again, facing out or turned.
  function read(el) {
    const front = el.classList.contains('k'), paint = front ? el.querySelector('.sp') : el, { box, sp, sw, color, tags } = el.dataset;
    const face = [...el.querySelector(front ? '.cv' : '.pop').querySelectorAll('.blk, img')];
    return {
      id: +box, sp: +sp, sw: +sw, color, tags: tags ? tags.split('|') : [], face, title: face[0].textContent,
      hours: el.querySelector(front ? '.sp b' : '.hh').textContent, bg: paint.style.backgroundColor, ink: paint.style.color,
      full: !!el.querySelector('.seal, .star'), look: ['want', 'rest'].filter((c) => el.classList.contains(c)).join(' '), made: {},
    };
  }

  const coverW = (h) => Math.round(h * .75);

  // The same box as GameBox in cabinet.rs. Kept, so a redraw reuses it.
  function boxOf(g, front, h) {
    const key = `${front}${h}`;
    if (g.made[key]) return g.made[key];
    const cw = coverW(h), hours = document.createElement('b');
    const face = g.face.map((f) => { const c = f.cloneNode(true); if (c.matches('img')) { c.loading = 'eager'; c.decoding = 'sync'; } else c.style.fontSize = `${Math.round(Math.min(40, Math.max(13, cw * .113)))}px`; return c; });
    const el = node('div', `${front ? 'k' : 'sd'} ${g.look}`);
    el.style.height = `${h}px`;
    el.style.width = `${front ? g.sp + cw : g.sw}px`;
    hours.textContent = front ? g.hours : g.title;
    const paint = front ? node('span', 'sp', hours) : el;
    paint.style.backgroundColor = g.bg;
    paint.style.color = g.ink;
    if (front) {
      paint.style.width = `${g.sp}px`;
      hours.style.fontSize = `${Math.min(20, Math.max(16, g.sp * .55))}px`;
      const cover = node('span', 'cv', ...face, ...g.tags.map((t) => node('span', 'ptag', t)));
      cover.style.width = `${cw}px`;
      cover.style.height = '100%';
      el.append(paint, cover);
      if (g.full) el.append(node('span', 'seal', '100%'));
    } else {
      if (g.full) { const star = node('span', 'star'); star.innerHTML = STAR; el.append(star); }
      el.append(hours, node('span', 'hh', g.hours));
    }
    return g.made[key] = el;
  }

  // The rule in shelf.rs: face out while they fit, then turn the last ones,
  // then add a row.
  function pack(games, { h, room, gap }, keep) {
    const lay = (k) => {
      const rows = [[]];
      let x = 0;
      games.forEach((g, i) => {
        const front = i < k || g === keep, w = front ? g.sp + coverW(h) : g.sw, step = w + (front ? gap : SIDE_GAP);
        if (x + step > room && x > 0) { rows.push([]); x = 0; }
        rows.at(-1).push({ g, front, x, w });
        x += step;
      });
      return rows;
    };
    const fewest = lay(Math.min(games.length, 3)).length;
    for (let k = games.length; k > 0; k--) { const rows = lay(k); if (rows.length <= fewest) return rows; }
    return lay(0);
  }

  // ---- Shelves ----

  function survey(d) {
    return [...d.area.querySelectorAll('[data-drop]')].filter((el) => el.offsetHeight).map((el) => {
      const z = { el, name: el.dataset.drop, games: [...el.querySelectorAll('[data-box]')].map(read), at: -1, spots: [] };
      z.at = z.games.findIndex((g) => g.id === d.id);
      if (z.at >= 0) [d.g] = z.games.splice(z.at, 1);
      if (z.name === 'playing') return z;
      const [top, , , pad] = el.dataset.line.match(/[\d.]+/g).map(Number);
      return Object.assign(z, { h: +el.dataset.h, room: +el.dataset.room, gap: +el.dataset.gap, top, pad });
    });
  }

  const laid = (d, z, n) => pack(n === null ? z.games : z.games.toSpliced(n, 0, d.g), z, z.name === 'finishing' ? d.g : null);

  // Where the box would stand at each place, from the shelf's top left. Worked
  // out from the finished layout, never from boxes that are still moving.
  function spotAt(d, z, n) {
    return z.spots[n] ??= laid(d, z, n).flatMap((row, r) => row.filter((s) => s.g === d.g).map((s) => ({ x: z.pad + s.x + s.w / 2, y: r * (z.top + z.h + 9) + z.top + z.h / 2 })))[0];
  }

  // The stand-in for a shelf, with the game in hand at place `n` (null: not here).
  function draw(d, z, n) {
    if (z.name === 'playing') return drawPlaying(d, z, n !== null);
    const rows = laid(d, z, n), games = rows.flat(), open = games.length > 0, color = games[0]?.g.color ?? '#8a8792';
    if (n !== null) z.opened = true; // stays open until you let go
    z.view ??= z.el.appendChild(node('div', 'redraw'));
    z.el.toggleAttribute('data-open', z.opened || open);
    z.el.toggleAttribute('data-aim', n !== null);
    z.view.replaceChildren(...rows.map((row, r) => {
      const lights = node('div', 'gl'), line = node('div', 'line');
      line.style.cssText = z.opened || open ? `${z.el.dataset.line}; min-height: ${z.top + z.h}px` : '';
      for (const s of row) {
        const mine = s.g === d.g, box = boxOf(s.g, s.front, z.h);
        box.classList.toggle('pre', mine);
        box.style.marginRight = `${s.front ? z.gap : SIDE_GAP}px`;
        box.dataset.copy = s.g.id;
        line.append(box);
        if (mine) continue;
        const light = s.g.light ??= document.createElement('i');
        light.style.cssText = `left: ${z.pad + s.x}px; width: ${s.w}px; height: ${z.h}px; color: ${s.g.color}`;
        lights.append(light);
      }
      if (r + 1 < rows.length) return node('div', 'bd', node('div', 'stand', lights, line), node('div', 'strip'));
      const slab = z.el.querySelector(':scope > .bd > .slab').cloneNode(true);
      if (n !== null) {
        const name = document.createElement('strong'), numbered = /score|backlog|finishing/.test(z.name);
        name.textContent = d.g.title;
        slab.children[1].replaceChildren(name, ` goes here, ${numbered ? `${nth(n + 1)} of` : `spot ${n + 1} of`} ${games.length}`);
        slab.children[2]?.remove();
      }
      slab.style.background = `linear-gradient(${color}${open ? '38' : '10'}, ${color}${open ? '14' : '08'}), #ffffff${open ? '17' : '0c'}`;
      return node('div', 'bd', node('div', 'stand', lights, line), slab);
    }));
  }

  // Now playing sorts itself, so a game can only land on its dashed spot.
  function drawPlaying(d, z, here) {
    const lit = here && z !== d.home;
    z.el.toggleAttribute('data-aim', lit);
    if (z === d.home) (d.box.closest('.np-game') ?? d.box).toggleAttribute('data-away', !here);
    z.added?.forEach((n) => n.remove());
    z.added = null;
    if (!lit) return;
    const name = document.createElement('strong'), face = node('span', 'cv pre-face', ...d.g.face.map((f) => f.cloneNode(true)));
    name.textContent = d.g.title;
    z.added = [node('span', 'goes', name, ' goes here and starts today'), face];
    z.el.querySelector('.np-info').after(z.added[0]);
    z.el.querySelector('.spot').append(face);
  }

  // Runs `redo`, then slides every box, light and shelf from where it was.
  function change(d, zones, redo) {
    if (still()) return redo();
    const shelves = d.zones.filter((z) => z.name !== 'playing'), y = (el) => el.getBoundingClientRect().top;
    const slab = (z) => z.view?.querySelector('.slab') ?? z.el.querySelector(':scope > .bd > .slab');
    const boxes = (z) => zones.includes(z) ? [...(z.view ?? z.el).querySelectorAll(z.view ? '[data-copy]' : '[data-box]')] : [];
    const was = new Map(shelves.map((z) => [z, { top: y(z.el), edge: y(slab(z)), boxes: new Map(boxes(z).map((b) => [b.dataset.copy ?? b.dataset.box, b.getBoundingClientRect()])) }]));
    d.slides.forEach((a) => a.cancel());
    d.slides = [];
    redo();
    const moves = [];
    for (const z of shelves) {
      const old = was.get(z), top = y(z.el);
      moves.push([z.el, 0, old.top - top], [slab(z), 0, old.edge - old.top - y(slab(z)) + top]);
      if (z.view) for (const b of boxes(z)) {
        const from = old.boxes.get(b.dataset.copy), to = b.getBoundingClientRect(), g = z.games.find((g) => g.id === +b.dataset.copy);
        if (from && g) for (const el of [b, g.light]) moves.push([el, from.left - to.left, from.top - old.top - to.top + top]);
      }
    }
    for (const [el, dx, dy] of moves) {
      if (Math.hypot(dx, dy) > .5) d.slides.push(el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], { duration: 170, easing: 'cubic-bezier(.2, .7, .2, 1)' }));
    }
  }

  // ---- Aiming ----

  // Where a shelf really is, whatever is sliding.
  function place(d, el) {
    let x = 0, y = -d.scroller.scrollTop;
    for (let n = el; n; n = n.offsetParent) { x += n.offsetLeft; y += n.offsetTop; }
    return { x, y };
  }

  // The place whose preview is closest to the mouse. Beside or below the
  // shelves it stays put, and above them it goes back where it was.
  function aim(d) {
    const home = { zone: d.home, n: d.home.at };
    let zone = null, spot;
    for (const z of d.zones) {
      spot = place(d, z.el);
      if (z === d.zones[0] && d.y < spot.y) return home;
      if (d.y >= spot.y && d.y < spot.y + z.el.offsetHeight) { zone = z; break; }
    }
    if (!zone) return d.to ?? home;
    if (zone.name === 'playing') return { zone, n: Math.max(0, zone.at) };
    let best = null;
    for (let n = 0; n <= zone.games.length; n++) {
      const s = spotAt(d, zone, n), rows = Math.max(0, Math.abs(d.y - spot.y - s.y) - (zone.h + zone.top + 9) / 2) * 20;
      const far = Math.abs(d.x - spot.x - s.x) + rows - (d.to?.zone === zone && d.to.n === n ? STICKY : 0);
      if (!best || far < best.far) best = { zone, n, far };
    }
    return best;
  }

  function retarget(d) {
    const to = aim(d), old = d.to;
    if (old && to.zone === old.zone && to.n === old.n) return;
    const zones = [...new Set([old?.zone ?? d.home, to.zone])];
    d.to = to;
    change(d, zones, () => { for (const z of zones) draw(d, z, z === to.zone ? to.n : null); });
  }

  // ---- The drag itself ----

  // Smaller than on the shelf and held above the mouse, so the preview shows.
  const pose = (d) => `translate(${d.x - d.w * HAND / 2}px, ${d.y - HAND_H * HAND + 16}px) rotate(3deg) scale(${HAND})`;

  function begin(e) {
    const { box } = press, r = box.getBoundingClientRect(), area = box.closest('.fin-ov') ?? document.querySelector('.behind');
    const d = { box, area, id: +box.dataset.box, x: e.clientX, y: e.clientY, scroller: area.matches('.fin-ov') ? area : document.scrollingElement, slides: [], to: null };
    root.classList.add('dragging'); // also shows the Not rated shelf when it's empty
    d.zones = survey(d);
    d.home = d.zones.find((z) => z.at >= 0);
    if (!d.home) { root.classList.remove('dragging'); return; }
    d.w = d.g.sp + coverW(HAND_H);
    d.hand = node('div', 'hand', boxOf({ ...d.g, look: '', made: {} }, true, HAND_H));
    document.querySelector('.page').append(d.hand);
    try { document.body.setPointerCapture(e.pointerId); } catch {}
    d.hand.style.transform = pose(d);
    if (!still()) d.hand.animate([{ transform: `translate(${r.left}px, ${r.top}px) scale(${r.height / HAND_H})` }, { transform: pose(d) }], { duration: 130, easing: 'ease-out' });
    drag = d;
    retarget(d);
    d.frame = requestAnimationFrame(follow);
  }

  // Once per frame: scroll near the top and bottom, move the box, take aim.
  function follow() {
    const d = drag;
    if (!d) return;
    const up = EDGE - d.y, down = d.y - (innerHeight - EDGE);
    if (up > 0 || down > 0) d.scroller.scrollTop += up > 0 ? -Math.min(up, EDGE) / 5 : Math.min(down, EDGE) / 5;
    const now = `${d.x},${d.y},${d.scroller.scrollTop}`;
    if (now !== d.seen) {
      d.seen = now;
      d.hand.style.transform = pose(d);
      retarget(d);
    }
    d.frame = requestAnimationFrame(follow);
  }

  function finish(dropped) {
    const d = drag;
    if (!d) return;
    if (dropped) retarget(d);
    drag = null;
    cancelAnimationFrame(d.frame);
    hole.textContent = `:is(.behind, .fin-ov) [data-box="${d.id}"], :is(.behind, .fin-ov) [data-box="${d.id}"] * { visibility: hidden !important; }`;
    // Letting go also counts as a click, which would open the game.
    const swallow = (e) => { e.stopPropagation(); e.preventDefault(); };
    addEventListener('click', swallow, { capture: true });
    setTimeout(() => removeEventListener('click', swallow, { capture: true }), 0);

    const { zone, n } = d.to;
    if (!dropped || (zone === d.home && n === d.home.at)) return settle(d, dropped ? 180 : 240);
    // The stand-ins stay up until Rust has redrawn its shelves in the new
    // order, but never longer than this, whatever happens to the save.
    let settled = false;
    const ready = () => { if (!settled) { settled = true; watch.disconnect(); settle(d, 180); } };
    const watch = new MutationObserver(ready);
    watch.observe(d.area, { childList: true, subtree: true });
    setTimeout(ready, 1200);
    dioxus.send([d.id, zone.name, zone.games[n]?.id ?? null]);
  }

  // Back to the real shelves. The box in hand glides into its place there.
  function settle(d, ms) {
    change(d, [], () => {
      for (const z of d.zones) {
        z.view?.remove();
        z.view = null;
        z.added?.forEach((n) => n.remove());
        for (const a of ['data-aim', 'data-open']) z.el.removeAttribute(a);
      }
      for (const el of document.querySelectorAll('[data-away]')) el.removeAttribute('data-away');
      root.classList.remove('dragging');
    });
    const box = d.area.querySelector(`[data-box="${d.id}"]`), done = () => { hole.textContent = ''; d.hand.remove(); };
    if (!box || still()) return done();
    // Its shelf may be sliding, so aim for where that ends.
    const at = place(d, box), turned = box.classList.contains('sd');
    const glide = d.hand.animate([{ transform: d.hand.style.transform, opacity: 1 }, { transform: `translate(${at.x}px, ${at.y}px) scale(${box.offsetHeight / HAND_H})`, opacity: turned ? 0 : 1 }], { duration: ms, easing: 'cubic-bezier(.3, 0, .15, 1)', fill: 'forwards' });
    glide.finished.then(done, done);
    if (turned) setTimeout(() => { hole.textContent = ''; }, ms / 2);
    const stand = box.closest('.stand');
    if (stand) stand.querySelector('.gl').children[[...stand.querySelectorAll('[data-box]')].indexOf(box)]?.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 420, delay: 120, fill: 'backwards' });
  }

  addEventListener('pointerdown', (e) => {
    const box = e.target.closest?.('[data-drag]');
    if (!box || e.button !== 0 || e.pointerType === 'touch' || drag || document.querySelector('.hand')) return;
    press = { box, x: e.clientX, y: e.clientY };
  }, true);
  addEventListener('pointermove', (e) => {
    if (drag) { drag.x = e.clientX; drag.y = e.clientY; return; }
    if (!press) return;
    if (!(e.buttons & 1) || !press.box.isConnected) { press = null; return; }
    if (Math.hypot(e.clientX - press.x, e.clientY - press.y) >= START) { begin(e); press = null; }
  }, true);
  addEventListener('pointerup', (e) => {
    press = null;
    if (drag) { drag.x = e.clientX; drag.y = e.clientY; finish(true); }
  }, true);
  // However a drag gets cut off, the game goes home.
  addEventListener('pointercancel', () => { press = null; finish(false); }, true);
  addEventListener('blur', (e) => { if (e.target === window) { press = null; finish(false); } }, true);
  addEventListener('resize', () => finish(false));
  addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && drag) { e.stopPropagation(); e.preventDefault(); finish(false); }
  }, true);
  addEventListener('dragstart', (e) => { if (e.target.closest?.('[data-box]')) e.preventDefault(); }, true);
}
// Stays open, so drops can be sent for as long as the app runs.
await new Promise(() => {});
