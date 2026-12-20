// Regenerate the game and launcher icons, the launcher master and the splash/setup/Home wordmark.
// Run node tools/dev/launcher-icon.js with Chrome installed (or set CHROME to a Chromium executable).
'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');
const repo = path.resolve(__dirname, '../..');
const res = path.join(repo, 'crates/mvs-app/res');
const sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];

const svg = ([x, y, w, h], body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="${x} ${y} ${w} ${h}">${body}</svg>`;
const g = (transform, body) => `<g transform="${transform}">${body}</g>`;
const p = (d, fill) => `<path fill="#${fill}" fill-rule="evenodd" d="${d}"/>`;
const stack = (shape, layers) => layers.map(([x, y, fill]) => g(`translate(${x} ${y})`, p(shape, fill))).join('');

// Letter outlines keep the badge independent of installed fonts.
const C = 'M68 13 Q58 0 37 0 Q0 0 0 40 Q0 80 37 80 Q57 80 68 66 L55 51 Q48 60 38 60 Q23 60 23 40 Q23 20 38 20 Q48 20 54 28 Z';
const S = 'M57 10 Q46 0 29 0 Q2 0 2 25 Q2 41 23 48 Q35 52 35 57 Q35 62 28 62 Q20 62 10 54 L0 70 Q11 80 28 80 Q57 80 57 54 Q57 38 36 31 Q24 27 24 23 Q24 18 30 18 Q39 18 47 25 Z';
const L = 'M0 2H22V59H50V78H0Z';
const A = 'M0 78L23 2H50L73 78H50L47 65H25L22 78Z M30 48H43L36 22Z';
const I = 'M0 2H22V78H0Z';
const offsets = [0, 73, 125, 201, 263, 326, 355];
const letters = [C, L, A, S, S, I, C].map((d, i) => g(`translate(${offsets[i]} 0)`, p(d, '071d42'))).join('');
const tag = 'M38 0H552L509 64L537 60L483 133H0L34 70L6 73Z';
const tab = stack(tag, [[-5, 11, '051a3c'], [-2, 6, 'e77c0d'], [0, 0, 'ffcc32']]) +
  g('translate(70 18) skewX(-7) scale(.99 1.2)', letters);

const face = 'M43 40L257 58L255 42L343 55L355 68L578 38L538 154L535 276L347 259L313 314L247 262L17 286L53 154Z';
const ink = [
  'M52 255L86 92L83 70L145 75L150 176L199 79L254 84L221 237L181 241L203 131L152 244L120 247L115 130L93 251Z',
  'M270 74L322 80L306 211L366 90L414 84L311 276L257 239Z',
  'M448 79L532 69L542 79L526 134L482 136L489 110L485 105L465 107L459 113L450 142L454 146L498 146L514 164L492 238L478 250L385 242L374 230L388 188L432 188L425 211L429 216L449 217L455 212L465 181L461 176L418 176L402 159L427 96Z',
].join(' ');
// Keep the shadow below the notch above the V.
const edge = stack(face.replace('L255 42', 'L255 62'), [[-12, 22, '041c45'], [-6, 13, 'ee3443']]);
const mark = edge + p(face, 'fffef9') + p(ink, 'dd1430');
const logo = mark + g('translate(302 280) rotate(-5) scale(.56)', tab);

const stars = [[104, 115, 10], [451, 80, 7], [495, 111, 12], [149, 482, 10], [412, 495, 7], [213, 102, 5]];
const star = p('M0 -12Q1 -1 10 0Q1 1 0 12Q-1 1 -10 0Q-1 -1 0 -12', '94c7f5');
const sky = '<defs><radialGradient id="sky" cx=".54" cy=".44" r=".7">' +
  '<stop stop-color="#47bcff"/><stop offset=".54" stop-color="#2056a9"/><stop offset="1" stop-color="#081938"/>' +
  '</radialGradient></defs>' +
  '<rect x="7" y="7" width="586" height="586" rx="119" fill="url(#sky)" stroke="#4f7dbc" stroke-width="5"/>' +
  stars.map(([x, y, r]) => g(`translate(${x} ${y}) scale(${r / 10})`, star)).join('');

function color(body) {
  let defs = '';
  for (const [base, top, bottom] of [['dd1430','f12337','c90b2e'], ['ffcc32','ffdd49','ffba16']]) {
    const id = 'paint' + base;
    defs += `<linearGradient id="${id}" x1="0" x2="0" y1="0" y2="1">
      <stop stop-color="#${top}"/><stop offset=".54" stop-color="#${base}"/>
      <stop offset="1" stop-color="#${bottom}"/></linearGradient>`;
    body = body.replaceAll('#' + base, 'url(#' + id + ')');
  }
  return '<defs>' + defs + '</defs>' + body;
}

function icon(launcher, n) {
  // At taskbar sizes only the initials are readable.
  const body = n <= 40 ? g('translate(2 -18) scale(1.05 1.25)', mark) : logo;
  const fit = launcher ? 'translate(25 83) scale(.91 1.1)' : 'translate(4 30) scale(.98 1.36)';
  return svg([0, 0, 600, 600], (launcher ? sky : '') + g(fit, color(body)));
}

// In the browser, rasterise the paths at each target size.
async function render(jobs) {
  const result = {};
  for (const [key, src, width, height] of jobs) {
    const image = new Image();
    image.src = 'data:image/svg+xml;base64,' + btoa(src);
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    canvas.getContext('2d').drawImage(image, 0, 0, width, height);
    result[key] = canvas.toDataURL().split(',')[1];
  }
  document.body.textContent = JSON.stringify(result);
}

function rasterize(jobs) {
  const tmp = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'classic-icon-'));
  const page = path.join(tmp, 'icons.html');
  try {
    fs.writeFileSync(page, `<body><script>(${render})(${JSON.stringify(jobs)})</script>`);
    const chrome = process.env.CHROME || 'C:/Program Files/Google/Chrome/Application/chrome.exe';
    const html = execFileSync(chrome, [
      '--headless', '--disable-gpu', '--disable-background-networking', '--no-first-run',
      '--user-data-dir=' + path.join(tmp, 'profile'), '--virtual-time-budget=7000',
      '--dump-dom', pathToFileURL(page).href,
    ], { windowsHide: true, timeout: 30000, maxBuffer: 8000000, encoding: 'utf8' });
    const data = JSON.parse(html.split('<body>')[1].split('</body>')[0]);
    return Object.fromEntries(jobs.map(([key]) => [key, Buffer.from(data[key], 'base64')]));
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
  }
}

// An .ico of PNG images, smallest first (a 256 size is written as 0 in the directory).
function ico(pngs) {
  const head = Buffer.alloc(6 + 16 * pngs.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(pngs.length, 4);
  let at = head.length;
  pngs.forEach(([n, png], i) => {
    const e = 6 + 16 * i;
    head[e] = head[e + 1] = n >= 256 ? 0 : n;
    head.writeUInt16LE(1, e + 4);
    head.writeUInt16LE(32, e + 6);
    head.writeUInt32LE(png.length, e + 8);
    head.writeUInt32LE(at, e + 12);
    at += png.length;
  });
  return Buffer.concat([head, ...pngs.map(p => p[1])]);
}
const jobs = [['wordmark', svg([0, 30, 618, 339], color(logo)), 1236, 678],
              ['master', icon(true, 1024), 1024, 1024]];
for (const n of sizes) {
  jobs.push(['icon' + n, icon(false, n), n, n], ['launcher' + n, icon(true, n), n, n]);
}
const images = rasterize(jobs);
for (const name of ['icon', 'launcher']) {
  fs.writeFileSync(path.join(res, name + '.ico'), ico(sizes.map(n => [n, images[name + n]])));
}
fs.writeFileSync(path.join(res, 'launcher.png'), images.master);
fs.writeFileSync(path.join(repo, 'crates/mvs-ui/launcher/wordmark.png'), images.wordmark);
