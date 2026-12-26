// The box off the shelf: clicking a game flies its box from the shelf to its
// page, and "Put it back" flies it home. Everything moves with transform and
// opacity only, handed to the browser as ready-made keyframes, so it runs off
// the main thread at the screen's own rate. A finished game flies onto its
// shelf the same way. Rust draws the pages, and calls gtFlight.back() before it
// closes a game's page, and pack() and shelve() around saving a finished game.
if (!window.gtFlight) window.gtFlight = (() => {
  const OUT_MS = 340, BACK_MS = 306, STEPS = 60, EYE = 1400; // EYE: the perspective in glow.css
  const $ = (q, el = document) => el.querySelector(q);
  const mix = (a, b, u) => a + (b - a) * u;
  const ramp = (a, b, u) => Math.min(1, Math.max(0, (u - a) / (b - a)));
  const bezier = (x1, y1, x2, y2) => (x) => {
    const f = (a, b, t) => 3 * a * t * (1 - t) ** 2 + 3 * b * t * t * (1 - t) + t ** 3;
    let lo = 0, hi = 1, t = x;
    for (let i = 0; i < 30; i++) {
      t = (lo + hi) / 2;
      if (f(x1, x2, t) < x) lo = t; else hi = t;
    }
    return f(y1, y2, t);
  };
  const OUT = bezier(.32, .12, .12, 1), BACK = bezier(.45, .05, .2, 1);

  const still = () => !!$('.page.still') || matchMedia('(prefers-reduced-motion: reduce)').matches;
  const boxOf = (id) => $(`.behind [data-box="${id}"]`);
  const faces = (btn) => btn.classList.contains('k');

  // Whether the mouse or keyboard has the box tilted, or a turned box's cover swung out.
  const swung = (btn) => faces(btn) ? getComputedStyle(btn).transform.startsWith('matrix3d') : getComputedStyle($('.pop', btn)).visibility === 'visible';

  // Leaves the box's gap on the shelf. A style rule rather than a class, so it
  // holds when the shelf is redrawn (Move up can turn or move the box).
  const hole = document.head.appendChild(document.createElement('style'));
  const takeOff = (id) => { hole.textContent = `.behind [data-box="${id}"] { visibility: hidden; } .behind [data-box="${id}"] * { visibility: hidden !important; }`; };
  const fillHole = () => { hole.textContent = ''; };

  // Where a box stands on its shelf, in the big box's own terms.
  function shelfPose(btn, fly, spineW, opened) {
    const H = fly.offsetHeight, W = fly.offsetWidth, to = fly.getBoundingClientRect(), now = btn.getBoundingClientRect();
    const h = btn.offsetHeight, w = btn.offsetWidth, front = faces(btn), grow = now.height / h;
    const cx = now.left + now.width / 2 - (to.left + to.width / 2), cy = now.top + now.height / 2 - (to.top + to.height / 2);
    const pop = $('.pop', btn);
    // A turned box whose cover the mouse has swung out to the right starts open, like a box facing out.
    if (front || (opened && pop && !pop.classList.contains('flip'))) {
      const s = front ? $('.sp', btn).offsetWidth : w, coverW = front ? w - s : pop.offsetWidth;
      const k = h * grow / H;
      // The big box turns about its own middle, which moves its cover a little.
      const turn = front && opened ? -6 : 0, aside = spineW / 2 * Math.sin(turn * Math.PI / 180) * k;
      return { x: cx + (front ? s / 2 : (s + coverW) / 2) * grow - aside, y: cy, k, turn, hinge: 0, spine: s * H / (h * spineW) };
    }
    // Spine out: a quarter turn, so the spine faces you. It stands nearer the eye by
    // half a cover, less half a spine for the middle the box turns about.
    const near = EYE / (EYE - (W - spineW) / 2), k = h * grow / (H * near), spine = w * H / (h * spineW);
    return { x: cx - spineW * (1 - spine) * near * k / 2, y: cy, k, turn: 90, hinge: -90, spine };
  }

  // The shelf's own drawing of the box, laid under the big one so both ends
  // match exactly. It also covers the wait for the bigger cover picture.
  function addCopies(btn, big, H, spineW, end = '') {
    const h = btn.offsetHeight, front = faces(btn);
    const side = (front ? $('.sp', btn) : btn).cloneNode(true), sideW = front ? $('.sp', btn).offsetWidth : btn.offsetWidth;
    if (!front) $('.pop', side)?.remove();
    // The app's markup, as a plain span: a button inside the page could be reached with Tab.
    const back = document.createElement('span'), cover = document.createElement('span');
    back.className = (front ? 'sp' : 'sd') + ' copy copy-side';
    back.style.cssText = side.style.cssText;
    back.append(...side.childNodes);
    Object.assign(back.style, { width: sideW + 'px', height: h + 'px', margin: 0, transform: `scale(${spineW / sideW}, ${H / h})` });
    back.dataset.end = cover.dataset.end = end;
    $('.side', big).prepend(back);

    const from = $(front ? '.cv' : '.pop', btn), w = from.offsetWidth;
    cover.className = 'cv copy copy-cover';
    cover.append(...from.cloneNode(true).childNodes);
    Object.assign(cover.style, { width: w + 'px', height: h + 'px', transform: `scale(${H / h})` });
    for (const img of cover.querySelectorAll('img')) { img.loading = 'eager'; img.decoding = 'sync'; }
    $('.front', big).prepend(cover);
  }

  // The parts only the big box has: its edge, and the light on it. `over` says how much they show.
  function extras(big, tilt, over, options) {
    const dark = gtTilt.light(tilt).side, shade = $('.side > .shade', big);
    return [
      ...[...big.querySelectorAll('.edge, .shine')].map((n) => n.animate(over, options)),
      shade.animate(over.map((f) => ({ opacity: (f.opacity * dark).toFixed(4) })), options),
    ];
  }

  // A cover swung out to the left folds shut while the spine comes forward.
  function foldFlip(btn, ov) {
    const pop = $('.pop.flip', btn);
    if (!pop) return;
    const r = pop.getBoundingClientRect(), copy = pop.cloneNode(true);
    copy.style.cssText = `position: fixed; z-index: 1; left: ${r.left}px; top: ${r.top}px; right: auto; bottom: auto; width: ${r.width}px; height: ${r.height}px; visibility: visible; transition: none`;
    ov.append(copy);
    const kf = [{ transform: 'perspective(900px) rotateY(0)', opacity: 1 }, { transform: 'perspective(900px) rotateY(-80deg)', opacity: 0 }];
    copy.animate(kf, { duration: OUT_MS * .4, fill: 'both', easing: 'ease-in' }).finished.then(() => copy.remove(), () => {});
  }

  // Runs the motion between a shelf box and the big one: u = 0 is on the shelf, u = 1 on the page.
  function fly({ ov, btn, back, tilt, opened }) {
    const el = $('.fly', ov), big = $('.big', ov), side = $('.side', big), spineW = side.offsetWidth, H = el.offsetHeight;
    const seal = $('.seal', big), art = $('.big-art', big), ms = back ? BACK_MS : OUT_MS, ease = back ? BACK : OUT;
    const a = shelfPose(btn, el, spineW, opened), lift = Math.min(46, 14 + Math.hypot(a.x, a.y) * .05);
    big.querySelectorAll('.copy').forEach((n) => n.remove());
    addCopies(btn, big, H, spineW);
    const frames = { el: [], big: [], side: [], over: [], under: [], seal: [] }, up = H / btn.offsetHeight;
    for (let i = 0; i <= STEPS; i++) {
      const t = i / STEPS, u = back ? 1 - ease(t) : ease(t);
      // A small arc: up and out of the shelf, and down into it on the way home.
      const y = mix(a.y, 0, u) - lift * Math.sin(Math.PI * u) * (1 - u);
      frames.el.push({ transform: `translate(${mix(a.x, 0, u).toFixed(3)}px, ${y.toFixed(3)}px) scale(${(a.k ** (1 - u)).toFixed(5)})` });
      frames.big.push({ transform: `rotateX(${mix(0, tilt.x, u).toFixed(3)}deg) rotateY(${mix(a.turn, tilt.y, u).toFixed(3)}deg)` });
      frames.side.push({ transform: `rotateY(${mix(a.hinge, -90, u).toFixed(3)}deg) scaleX(${mix(a.spine, 1, u).toFixed(5)})` });
      frames.over.push({ opacity: ramp(.12, .55, u).toFixed(4) });
      frames.under.push({ opacity: (1 - ramp(.6, .95, u)).toFixed(4) });
      // The gold seal is relatively bigger on the shelf.
      const off = (1 - u) * up;
      frames.seal.push({ transform: `translate(${(off * 9 - 14 * (1 - u)).toFixed(2)}px, ${(14 * (1 - u) - off * 11).toFixed(2)}px) translateZ(1px) scale(${mix(50 * up / 64, 1, u).toFixed(4)}) rotate(10deg)` });
    }
    const go = (node, kf, o = {}) => node.animate(kf, { duration: ms, fill: 'both', ...o });
    const list = [go(el, frames.el), go(big, frames.big), go(side, frames.side), go($('.bs', big), frames.over), go($('.copy-side', big), frames.under)];
    // Until the bigger picture is here, the shelf's own cover stays under it.
    if (!art || art.complete) list.push(go($('.copy-cover', big), frames.under));
    list.push(go($('.big-art, .big-blk', big), frames.over));
    if (seal) list.push(go(seal, frames.seal));
    list.push(...extras(big, tilt, frames.over, { duration: ms, fill: 'both' }));
    const bg = [{ opacity: 0 }, { opacity: 1 }], text = [{ opacity: 0, transform: 'translateX(22px)' }, { opacity: 1, transform: 'none' }];
    if (back) {
      list.push(go($('.ov-bg', ov), bg.reverse(), { easing: 'ease-in-out', duration: ms * .7, delay: ms * .18 }));
      list.push(go($('.game-col', ov), text.reverse(), { easing: 'ease-in', duration: ms * .24 }));
    } else {
      list.push(go($('.ov-bg', ov), bg, { easing: 'ease-out', duration: ms * .6 }));
      list.push(go($('.game-col', ov), text, { easing: 'cubic-bezier(.2, .7, .2, 1)', duration: ms * .55, delay: ms * .45 }));
    }
    return list;
  }

  // The open game page: { ov, id, phase: 'out' | 'here' | 'back', list, done }
  let open = null, click = null;
  const settled = (list, then) => Promise.all(list.map((a) => a.finished)).then(then, () => {});

  // A game page was just added, before its first paint.
  function arrive(ov) {
    const id = ov.dataset.game, from = click, btn = boxOf(id);
    const me = open = { ov, id, phase: 'here', list: [] };
    click = null;
    // Only a click on its box sends it flying, not a search or closing Edit.
    if (still() || !btn || from?.id !== id || performance.now() - from.at > 1500) {
      ov.classList.add('fade');
      return;
    }
    me.phase = 'out';
    ov.classList.add('flying');
    if (from.opened) foldFlip(btn, ov);
    me.list = fly({ ov, btn, opened: from.opened, tilt: { y: 30, x: 0 } });
    takeOff(id);
    settled(me.list, () => { if (me === open && me.phase === 'out') rest(me); });
  }

  // The box has arrived: hand it over to the page's own styles.
  function rest(me) {
    me.phase = 'here';
    me.list.forEach((a) => a.cancel());
    me.list = [];
    me.ov.classList.remove('flying');
    me.ov.querySelectorAll('.copy-side').forEach((n) => n.remove());
    const art = $('.big-art', me.ov), clear = () => me.ov.querySelectorAll('.copy-cover').forEach((n) => { if (me.phase === 'here') n.remove(); });
    if (!art || art.complete) return clear();
    art.addEventListener('load', clear, { once: true });
    art.addEventListener('error', clear, { once: true });
  }

  // The page is closed: show the box on its shelf in the same frame.
  function land(me) {
    const btn = boxOf(me.id);
    me.ov.style.visibility = 'hidden';
    if (btn) btn.style.transition = 'none';
    fillHole();
    if (btn) requestAnimationFrame(() => requestAnimationFrame(() => { btn.style.transition = ''; }));
  }

  // Sends the box home. The promise is done when the page can be removed.
  function back() {
    const me = open;
    if (!me) return Promise.resolve(true);
    return me.done ??= new Promise((resolve) => {
      me.resolve = resolve;
      const finish = () => { land(me); resolve(true); };
      const { ov } = me, btn = boxOf(me.id), wasOut = me.phase === 'out';
      me.phase = 'back';
      ov.style.pointerEvents = 'none';
      // Changed your mind on the way out: the same motion runs backwards.
      if (wasOut) {
        me.list.forEach((a) => a.reverse());
        return settled(me.list, finish);
      }
      if (still()) return finish();
      if (!btn) {
        me.list = [ov.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 160, easing: 'ease-out', fill: 'both' })];
        return settled(me.list, finish);
      }
      takeOff(me.id);
      const r = btn.getBoundingClientRect(), mid = r.top + r.height / 2;
      // Only when its spot has really left the screen, so the page doesn't jump.
      if (mid < 0 || mid > innerHeight) btn.scrollIntoView({ block: 'center', behavior: 'instant' });
      const tilt = gtTilt.of($('.big', ov));
      ov.classList.add('flying');
      me.list = fly({ ov, btn, back: true, tilt });
      settled(me.list, finish);
    });
  }

  // A finished game onto its shelf. before = where the ranked boxes stood, id -> { x, top }.
  const LAND_MS = 680, ranked = '.behind [data-ranked] [data-box]';
  let before = null, landing = null;
  const spot = (b) => ({ x: b.offsetLeft, top: Math.round(b.closest('.bd').getBoundingClientRect().top - b.closest('.cab').getBoundingClientRect().top) });
  // The light behind a box: the shelf keeps one per box, in the same order.
  const lightOf = (b) => { const stand = b.closest('.stand'); return $('.gl', stand).children[[...stand.querySelectorAll('[data-box]')].indexOf(b)]; };

  // Before saving: notes where everything stands. False means no flight.
  function pack() {
    before = null;
    if (still() || !$('.fin-ov .lander .big')) return false;
    before = {};
    for (const b of document.querySelectorAll(ranked)) before[b.dataset.box] = spot(b);
    $('.fin-ov').style.pointerEvents = 'none';
    return true;
  }

  // After saving: waits for the game to be on its shelf behind the finish page,
  // then flies it there. The promise is done when the finish page can go.
  async function shelve(id) {
    const ov = $('.fin-ov'), find = () => $(`.behind [data-ranked] [data-box="${id}"]`);
    if (!ov) return true;
    for (const t = performance.now(); !find() && performance.now() - t < 500;) await new Promise((r) => setTimeout(r, 8));
    const to = find(), from = $(`.fin-ov .mini-cab [data-box="${id}"]`);
    // A platform filter can hide the game, and then there's nowhere to fly to.
    if (!to || !from) {
      await ov.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 160, easing: 'ease-out', fill: 'both' }).finished;
      return true;
    }
    to.closest('[data-ranked]').scrollIntoView({ block: 'center', behavior: 'instant' });
    const now = spot(to), slides = [];
    for (const b of to.closest('[data-ranked]').querySelectorAll('[data-box]')) {
      const was = before?.[b.dataset.box], is = spot(b);
      if (b !== to && was && was.x !== is.x && is.top === now.top) slides.push([b, was.x - is.x], [lightOf(b), was.x - is.x]);
    }
    await new Promise((resolve) => {
      const list = land(ov, from, to, slides), glow = list.pop();
      takeOff(id);
      landing = { done() {
        if (!landing) return;
        landing = null;
        ov.style.display = 'none';
        to.style.transition = 'none';
        fillHole();
        list.forEach((a) => a.cancel());
        requestAnimationFrame(() => requestAnimationFrame(() => { to.style.transition = ''; }));
        resolve();
      } };
      // The light keeps settling after the box is down.
      glow.finished.then(() => glow.cancel(), () => {});
      settled(list, () => landing?.done());
    });
    return true;
  }

  // One motion between two shelf boxes: up off the finish shelf, turning to
  // show its spine on the way, then down into the gap.
  function land(ov, from, to, slides) {
    const el = $('.lander .fly', ov), big = $('.big', el), side = $('.side', big), H = el.offsetHeight, spineW = side.offsetWidth, seal = $('.seal', big);
    ov.classList.add('flying');
    const a = shelfPose(from, el, spineW), b = shelfPose(to, el, spineW);
    addCopies(to, big, H, spineW, 'to');
    addCopies(from, big, H, spineW, 'from');
    from.style.visibility = 'hidden';
    const top = Math.max(200 - innerHeight / 2, Math.min(a.y, b.y) - 30);
    const mid = { x: (a.x + b.x) / 2, y: Math.min(top, (a.y + b.y) / 2), k: Math.max(.66, a.k * 1.15), turn: 26, hinge: -90, spine: 1 };
    // A curve through start, middle and end with no stop on the way.
    const curve = (p, u, f = (v) => v) => {
      const s = f(a[p]), e = f(b[p]), c = 2 * f(mid[p]) - (s + e) / 2;
      return s * (1 - u) ** 2 + 2 * c * u * (1 - u) + e * u * u;
    };
    const ease = bezier(.4, .02, .22, 1), frames = { el: [], big: [], side: [], over: [], from: [], to: [], seal: [] };
    for (let i = 0; i <= 90; i++) {
      const u = ease(i / 90);
      frames.el.push({ transform: `translate(${curve('x', u).toFixed(3)}px, ${curve('y', u).toFixed(3)}px) scale(${Math.exp(curve('k', u, Math.log)).toFixed(5)})` });
      frames.big.push({ transform: `rotateY(${curve('turn', u).toFixed(3)}deg)` });
      frames.side.push({ transform: `rotateY(${Math.max(-90, curve('hinge', u)).toFixed(3)}deg) scaleX(${Math.exp(curve('spine', u, Math.log)).toFixed(5)})` });
      frames.over.push({ opacity: (ramp(.04, .25, u) * (1 - ramp(.75, .96, u))).toFixed(4) });
      frames.from.push({ opacity: u < .5 ? 1 : 0 });
      frames.to.push({ opacity: u < .5 ? 0 : 1 });
      const near = 1 - 4 * u * (1 - u), r = H / mix(from.offsetHeight, to.offsetHeight, u);
      frames.seal.push({
        opacity: faces(to) ? 1 : 1 - ramp(.6, .8, u),
        transform: `translate(${(near * (9 * r - 14)).toFixed(2)}px, ${(near * (14 - 11 * r)).toFixed(2)}px) translateZ(1px) scale(${mix(1, 50 * r / 64, near).toFixed(4)}) rotate(10deg)`,
      });
    }
    const go = (node, kf, o = {}) => node.animate(kf, { duration: LAND_MS, fill: 'both', ...o });
    const part = (node, kf, s, e, easing) => go(node, kf, { delay: LAND_MS * s, duration: LAND_MS * (e - s), easing });
    const list = [go(el, frames.el), go(big, frames.big), go(side, frames.side), go($('.bs', big), frames.over), go($('.big-art, .big-blk', big), frames.over)];
    for (const n of big.querySelectorAll('.copy')) list.push(go(n, frames[n.dataset.end]));
    if (seal) list.push(go(seal, frames.seal));
    list.push(...extras(big, { y: 30, x: 0 }, frames.over, { duration: LAND_MS, fill: 'both' }));
    list.push(part($('.sheet', ov), [{ opacity: 1 }, { opacity: 0 }], 0, .26, 'ease-out'));
    list.push(part($('.ov-bg', ov), [{ opacity: 1 }, { opacity: 0 }], .1, .55, 'ease-in-out'));
    // Neighbors slide over together, with their light, and are still before the box comes down.
    for (const [node, dx] of slides) list.push(part(node, [{ transform: `translateX(${dx}px)` }, { transform: 'none' }], .3, .72, 'cubic-bezier(.3, 0, .15, 1)'));
    // Its light comes on as it lands, bright at first, then settles with the others.
    const glow = [{ opacity: 0 }, { opacity: 1, filter: 'brightness(1.9)', offset: .3 }, { opacity: 1, filter: 'brightness(1)' }];
    list.push(lightOf(to).animate(glow, { delay: LAND_MS * .8, duration: LAND_MS * 1.3, fill: 'backwards', easing: 'ease-out' }));
    return list;
  }

  // Esc on the way: the game is already saved, so jump to the end.
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape') landing?.done(); }, true);

  document.addEventListener('click', (e) => {
    const btn = e.target.closest?.('.behind [data-box]');
    if (btn) click = { id: btn.dataset.box, at: performance.now(), opened: swung(btn) };
  }, true);

  // Runs after each batch of page changes and before they're painted.
  new MutationObserver(() => {
    const ov = $('.game-ov');
    if (ov === (open?.ov ?? null)) return;
    if (open) {
      fillHole();
      open.resolve?.(true);
      open = null;
    }
    if (ov) arrive(ov);
  }).observe(document.body, { childList: true, subtree: true });

  return { back, pack, shelve };
})();
