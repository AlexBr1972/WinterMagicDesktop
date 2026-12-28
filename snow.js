const byId = id => document.getElementById(id);
const motion = byId('motion');
const brush = byId('brush');
const english = document.documentElement.lang === 'en';
// On disk, directory links do not resolve to index.html automatically.
if (location.protocol === 'file:') byId('language').href += 'index.html';
const preference = matchMedia('(prefers-reduced-motion: reduce)');
let paused = preference.matches;

function labelMotion() {
  const label = english ? (paused ? 'Resume snowfall' : 'Pause snowfall')
    : (paused ? 'Возобновить снегопад' : 'Приостановить снегопад');
  motion.title = label;
  motion.setAttribute('aria-label', label);
  document.body.classList.toggle('paused', paused);
}

motion.hidden = false;
labelMotion();

// The note is a web demo. Only this page's own canvas responds to the pointer.
const ridge = byId('ridge');
const texture = byId('snow');
const bank = ridge.getContext('2d');
const sky = byId('flakes');
const ctx = sky.getContext('2d');
const depths = new Float32Array(128).fill(1);
let flakes = [], width, height, visible = true, raf, previous, thaw = 0;
let snowReady = false;

function drawBank() {
  if (!snowReady) return;
  bank.clearRect(0, 0, 1024, 64);
  for (let i = 0; i < depths.length; i++) {
    const h = Math.round(64 * depths[i]);
    if (h > 0) bank.drawImage(texture, i * 8, 0, 8, 64, i * 8, 64 - h, 8, h);
  }
}

function paint() {
  ctx.clearRect(0, 0, width, height);
  for (const flake of flakes) {
    ctx.fillStyle = `rgba(242,251,255,${flake.alpha})`;
    ctx.beginPath();
    ctx.arc(flake.x, flake.y, flake.radius, 0, Math.PI * 2);
    ctx.fill();
  }
}

function resize() {
  width = sky.clientWidth;
  height = sky.clientHeight;
  const scale = Math.min(devicePixelRatio, 2);
  sky.width = width * scale;
  sky.height = height * scale;
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  flakes = Array.from({length: Math.min(330, width * height / 4000)}, () => ({
    x: Math.random() * width, y: Math.random() * height,
    radius: .5 + Math.random() ** 2 * 2.4, alpha: .3 + Math.random() * .58,
  }));
  paint();
}

function tick(now) {
  raf = requestAnimationFrame(tick);
  if (now - previous < 32) return;
  const dt = Math.min(.1, (now - previous) / 1000);
  previous = now;
  for (const flake of flakes) {
    flake.y = (flake.y + dt * (11 + 12 * flake.radius)) % height;
    flake.x += dt * (6 + 8 * Math.sin(now * .001 + flake.y * .017));
    if (flake.x > width) flake.x -= width;
  }
  paint();
  if (thaw && now > thaw) {
    let done = true;
    for (let i = 0; i < depths.length; i++) {
      depths[i] = Math.min(1, depths[i] + dt * .32);
      if (depths[i] < 1) done = false;
    }
    drawBank();
    if (done) thaw = 0;
  }
}

function syncMotion() {
  cancelAnimationFrame(raf);
  labelMotion();
  if (!paused && visible && !document.hidden) {
    previous = performance.now();
    raf = requestAnimationFrame(tick);
  }
}
motion.onclick = () => { paused = !paused; syncMotion(); };
preference.onchange = event => { paused = event.matches; syncMotion(); };
document.addEventListener('visibilitychange', syncMotion);
new ResizeObserver(resize).observe(sky);
new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting;
  syncMotion();
}).observe(sky);

function sweep(center, radius) {
  for (let i = 0; i < depths.length; i++) {
    const distance = Math.abs(i / depths.length - center) / radius;
    depths[i] = Math.min(depths[i], Math.min(1, distance ** 3));
  }
  thaw = performance.now() + 950;
  drawBank();
}

texture.decode().then(() => {
  snowReady = true;
  drawBank();
  texture.hidden = true;
  brush.hidden = false;
  const drift = ridge.parentElement;
  drift.onpointerdown = drift.onpointermove = event => {
    const box = drift.getBoundingClientRect();
    sweep((event.clientX - box.left) / box.width, .15);
  };
  brush.onclick = () => {
    if (paused && thaw) {
      depths.fill(1);
      thaw = 0;
      drawBank();
    } else sweep(.49, .4);
  };
}).catch(() => { /* Keep the static snow image if decoding fails. */ });
