// Rend les visuels des installeurs depuis art.html (Chromium de Playwright, celui du dépôt genez).
//
//   node scripts/installer/render.mjs      (ou `just installer-art`)
//
// Sorties, commitées dans crates/app/installer/ (la CI ne les régénère pas) :
// - sidebar.bmp, header.bmp : BMP 24 bits (le seul format que lit NSIS), en 2x : l'installeur
//   est « DPI aware » et étire l'image à la taille du contrôle, plus net à 150 et 200 %.
// - dmg-background.tiff : 1x + 2x dans un même TIFF (tiffutil), Finder choisit selon l'écran.
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");
const out = join(root, "crates", "app", "installer");
const genez = process.env.GENEZ_DIR ?? join(root, "..", "genez-suite-web");
const { chromium } = createRequire(join(genez, "package.json"))("@playwright/test");

/** BMP 24 bits non compressé, lignes de bas en haut, chaque ligne alignée sur 4 octets. */
function bmp24(width, height, rgba) {
  const row = Math.ceil((width * 3) / 4) * 4;
  const buf = Buffer.alloc(54 + row * height);
  buf.write("BM", 0);
  buf.writeUInt32LE(buf.length, 2);
  buf.writeUInt32LE(54, 10);
  buf.writeUInt32LE(40, 14);
  buf.writeInt32LE(width, 18);
  buf.writeInt32LE(height, 22);
  buf.writeUInt16LE(1, 26);
  buf.writeUInt16LE(24, 28);
  buf.writeUInt32LE(row * height, 34);
  buf.writeInt32LE(2835, 38); // 72 dpi
  buf.writeInt32LE(2835, 42);
  for (let y = 0; y < height; y++) {
    const dst = 54 + (height - 1 - y) * row;
    for (let x = 0; x < width; x++) {
      const s = (y * width + x) * 4;
      buf[dst + x * 3] = rgba[s + 2];
      buf[dst + x * 3 + 1] = rgba[s + 1];
      buf[dst + x * 3 + 2] = rgba[s];
    }
  }
  return buf;
}

/** Pixels RGBA d'un PNG, décodé par le navigateur (pas de dépendance de décodage). */
async function pixels(page, png) {
  return page.evaluate(async (b64) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const canvas = new OffscreenCanvas(img.width, img.height);
    const ctx = canvas.getContext("2d");
    ctx.drawImage(img, 0, 0);
    const data = ctx.getImageData(0, 0, img.width, img.height);
    return { width: img.width, height: img.height, data: Array.from(data.data) };
  }, png.toString("base64"));
}

async function shoot(browser, scale, id) {
  const page = await browser.newPage({ deviceScaleFactor: scale });
  await page.goto(pathToFileURL(join(here, "art.html")).href);
  await page.evaluate(() => document.fonts.ready);
  const png = await page.locator(`#${id}`).screenshot();
  await page.close();
  return png;
}

mkdirSync(out, { recursive: true });
const browser = await chromium.launch();
const scratch = await browser.newPage();

for (const id of ["sidebar", "header"]) {
  const { width, height, data } = await pixels(scratch, await shoot(browser, 2, id));
  writeFileSync(join(out, `${id}.bmp`), bmp24(width, height, data));
  console.log(`${id}.bmp ${width}×${height}`);
}

const tmp = join(out, ".dmg-tmp");
mkdirSync(tmp, { recursive: true });
writeFileSync(join(tmp, "bg.png"), await shoot(browser, 1, "dmg"));
writeFileSync(join(tmp, "bg@2x.png"), await shoot(browser, 2, "dmg"));
await browser.close();
// tiffutil (macOS) : une image par densité dans le même fichier.
execFileSync("tiffutil", [
  "-cathidpicheck",
  join(tmp, "bg.png"),
  join(tmp, "bg@2x.png"),
  "-out",
  join(out, "dmg-background.tiff"),
]);
rmSync(tmp, { recursive: true });
console.log("dmg-background.tiff 660×400 @1x/@2x");
