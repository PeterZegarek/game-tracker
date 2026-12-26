// The big box on a game's page turns toward the mouse, far enough to show the
// spine, the opening edge, the top and the bottom. One small loop, asleep
// whenever the box is still, that only writes transform and opacity.
if (!window.gtTilt) window.gtTilt = (() => {
  const REST = 30, SIDEWAYS = 85, UPDOWN = 44, EASE = .12; // degrees, and seconds
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  let big = null, at, aim, raf = 0, last = 0;

  // How dark the front and the spine are when turned from the light. At rest it matches glow.css.
  function light({ y, x }) {
    const flat = Math.cos(x * Math.PI / 180), turn = y * Math.PI / 180;
    return { front: Math.max(0, .5 * (.87 - Math.cos(turn) * flat)), side: Math.max(0, .42 * (.75 - Math.sin(turn) * flat)) };
  }

  function paint() {
    const dark = light(at);
    big.style.transform = `rotateX(${at.x.toFixed(3)}deg) rotateY(${at.y.toFixed(3)}deg)`;
    big.querySelector('.shine > .shade').style.opacity = dark.front.toFixed(3);
    big.querySelector('.side > .shade').style.opacity = dark.side.toFixed(3);
    big.querySelector('.gloss').style.transform = `translateX(${((at.y - 10) * .9).toFixed(2)}%)`;
  }

  function step(now) {
    raf = 0;
    if (!big?.isConnected || big.closest('.flying')) return;
    const k = 1 - Math.exp(-Math.min(.05, last ? (now - last) / 1000 : .008) / EASE);
    last = now;
    at.y += (aim.y - at.y) * k;
    at.x += (aim.x - at.x) * k;
    paint();
    if (Math.hypot(aim.y - at.y, aim.x - at.x) > .02) raf = requestAnimationFrame(step); else last = 0;
  }

  document.addEventListener('mousemove', (e) => {
    const ov = e.target.closest?.('.ov'), box = ov?.querySelector('.game-sheet .big');
    if (!box || calm.matches || ov.matches('.flying, .still *')) return;
    if (box !== big) { big = box; at = { y: REST, x: 0 }; last = 0; }
    const r = ov.getBoundingClientRect();
    // The box shows the side the mouse is on.
    aim = { y: REST - ((e.clientX - r.left) / r.width - .3) * SIDEWAYS, x: ((e.clientY - r.top) / r.height - .5) * UPDOWN };
    raf ||= requestAnimationFrame(step);
  });

  // Where a box is turned to right now, for the flight that takes over.
  const of = (box) => box === big ? { ...at } : { y: REST, x: 0 };
  return { of, light };
})();
