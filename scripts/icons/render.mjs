// Dessine les icônes de l'app et du site depuis les deux logos rangés à côté de ce fichier (source unique).
//
//   node scripts/icons/render.mjs      (ou `just icons`)
//
// Sorties, commitées (la CI ne les régénère pas) :
// - crates/app/icons/ : tuile sombre + logo en dégradé. icon.icns depuis la tuile macOS (squircle de 824 px dans
//   1 024, la grille d'Apple, ombre comprise) ; le reste (PNG, .ico, Square*Logo) depuis une tuile plus large, sans
//   ombre, pour la barre des tâches de Windows et Linux. Déclinées par `tauri icon`.
// - src/app/ du dépôt genez (GENEZ_DIR, ../genez-suite-web par défaut) : tuile rouge + logo plat blanc, la seule lisible à 16 px. icon.svg, favicon.ico (16, 32, 48 ;
//   logo agrandi à 16 px), apple-icon.png (180, opaque, à bord perdu : iOS arrondit lui-même).
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");
// Le site (favicon, icon.svg, apple-icon) vit dans le dépôt genez ; Playwright est pris dans ses dépendances.
const genez = process.env.GENEZ_DIR ?? join(root, "..", "genez-suite-web");
const { chromium } = createRequire(join(genez, "package.json"))("@playwright/test");

const logoSize = 513; // viewBox des deux logos
const gradientLogo = readFileSync(join(here, "bobine-logo-gradient.svg"), "utf8")
  .replace(/^<svg[^>]*>/, "")
  .replace(/<\/svg>\s*$/, "");
const flatPath = readFileSync(join(here, "bobine-logo-flat.svg"), "utf8").match(/ d="([^"]+)"/)[1];

/** Superellipse d'exposant 5 : approche le coin continu des icônes d'Apple (un arrondi simple fait « bouton »). */
function squircle(x, y, size, steps = 256) {
  const a = size / 2;
  const pts = [];
  for (let i = 0; i < steps; i++) {
    const t = (i / steps) * 2 * Math.PI;
    const c = Math.cos(t);
    const s = Math.sin(t);
    pts.push(`${(x + a + a * Math.sign(c) * Math.abs(c) ** 0.4).toFixed(2)} ${(y + a + a * Math.sign(s) * Math.abs(s) ** 0.4).toFixed(2)}`);
  }
  return `M${pts.join("L")}Z`;
}

/** Place un logo (viewBox 513) centré dans un carré de côté `box`, à la fraction `k` de ce côté. */
function placed(body, center, box, k) {
  const s = box * k;
  const o = center - s / 2;
  return `<g transform="translate(${o.toFixed(2)} ${o.toFixed(2)}) scale(${(s / logoSize).toFixed(5)})">${body}</g>`;
}

const svg = (view, body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${view} ${view}" width="${view}" height="${view}">${body}</svg>`;

/** Icône de l'app : tuile sombre et chaude, halo rouge derrière le logo, liseré clair en haut. */
function appIcon({ margin, shadow }) {
  const size = 1024 - margin * 2;
  const tile = squircle(margin, margin, size);
  return svg(
    1024,
    `<defs>
      <linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2b2521"/><stop offset="1" stop-color="#0f0d0c"/></linearGradient>
      <radialGradient id="glow" cx=".56" cy=".46" r=".5"><stop offset="0" stop-color="#ff2e3a" stop-opacity=".3"/><stop offset="1" stop-color="#ff2e3a" stop-opacity="0"/></radialGradient>
      <linearGradient id="rim" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".22"/><stop offset=".35" stop-color="#fff" stop-opacity="0"/></linearGradient>
      <clipPath id="tile"><path d="${tile}"/></clipPath>
      <filter id="tileShadow" x="-10%" y="-10%" width="120%" height="125%"><feDropShadow dx="0" dy="10" stdDeviation="14" flood-color="#1a0306" flood-opacity=".45"/></filter>
      <filter id="markShadow" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="${size * 0.014}" stdDeviation="${size * 0.022}" flood-color="#3a0008" flood-opacity=".6"/></filter>
    </defs>
    <path d="${tile}" fill="url(#bg)"${shadow ? ' filter="url(#tileShadow)"' : ""}/>
    <path d="${tile}" fill="url(#glow)"/>
    <path d="${tile}" fill="none" stroke="url(#rim)" stroke-width="6" clip-path="url(#tile)"/>
    <g filter="url(#markShadow)">${placed(gradientLogo, 512, size, 0.64)}</g>`,
  );
}

/** Icône du site : tuile rouge de la marque, logo plat blanc. `full` = carré à bord perdu (apple-icon). */
function webIcon({ k, full = false }) {
  const tile = full ? `<rect width="64" height="64" fill="url(#bg)"/>` : `<rect width="64" height="64" rx="14" fill="url(#bg)"/>`;
  return svg(
    64,
    `<defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#ff4a3d"/><stop offset="1" stop-color="#c8002a"/></linearGradient></defs>
    ${tile}${placed(`<path d="${flatPath}" fill="#fff" fill-rule="evenodd"/>`, 32, 64, k)}`,
  );
}

/** ICO = en-tête + répertoire + PNG bruts (accepté par tous les navigateurs depuis Vista). */
function ico(pngs) {
  const head = Buffer.alloc(6 + 16 * pngs.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(pngs.length, 4);
  let offset = head.length;
  pngs.forEach(({ size, data }, i) => {
    const e = 6 + 16 * i;
    head[e] = size === 256 ? 0 : size;
    head[e + 1] = size === 256 ? 0 : size;
    head.writeUInt16LE(1, e + 4);
    head.writeUInt16LE(32, e + 6);
    head.writeUInt32LE(data.length, e + 8);
    head.writeUInt32LE(offset, e + 12);
    offset += data.length;
  });
  return Buffer.concat([head, ...pngs.map((p) => p.data)]);
}

const browser = await chromium.launch();
const page = await browser.newPage();
async function png(markup, size, transparent = true) {
  await page.setViewportSize({ width: size, height: size });
  const sized = markup.replace(/width="\d+" height="\d+"/, `width="${size}" height="${size}"`);
  await page.setContent(`<style>html,body{margin:0;background:transparent}svg{display:block}</style>${sized}`);
  return page.screenshot({ omitBackground: transparent });
}

const tmp = mkdtempSync(join(tmpdir(), "bobine-icons-"));
try {
  // App
  writeFileSync(join(tmp, "macos.png"), await png(appIcon({ margin: 100, shadow: true }), 1024));
  writeFileSync(join(tmp, "desktop.png"), await png(appIcon({ margin: 40, shadow: false }), 1024));
  const tauri = (src, out) =>
    execFileSync(join(root, "node_modules/.bin/tauri"), ["icon", src, "-o", out], { cwd: root, stdio: "ignore" });
  tauri(join(tmp, "macos.png"), join(tmp, "macos"));
  tauri(join(tmp, "desktop.png"), join(tmp, "desktop"));
  const icons = join(root, "crates/app/icons");
  copyFileSync(join(tmp, "macos/icon.icns"), join(icons, "icon.icns"));
  for (const f of [
    "32x32.png", "64x64.png", "128x128.png", "128x128@2x.png", "icon.png", "icon.ico", "StoreLogo.png",
    "Square30x30Logo.png", "Square44x44Logo.png", "Square71x71Logo.png", "Square89x89Logo.png", "Square107x107Logo.png",
    "Square142x142Logo.png", "Square150x150Logo.png", "Square284x284Logo.png", "Square310x310Logo.png",
  ]) {
    copyFileSync(join(tmp, "desktop", f), join(icons, f));
  }

  // Site
  const app = join(genez, "src/app");
  writeFileSync(join(app, "icon.svg"), `${webIcon({ k: 0.68 })}\n`);
  writeFileSync(
    join(app, "favicon.ico"),
    ico([
      { size: 16, data: await png(webIcon({ k: 0.78 }), 16) },
      { size: 32, data: await png(webIcon({ k: 0.72 }), 32) },
      { size: 48, data: await png(webIcon({ k: 0.68 }), 48) },
    ]),
  );
  writeFileSync(join(app, "apple-icon.png"), await png(webIcon({ k: 0.6, full: true }), 180, false));
} finally {
  await browser.close();
  rmSync(tmp, { recursive: true, force: true });
}
console.log(`Icônes écrites dans crates/app/icons/ et ${app}.`);
