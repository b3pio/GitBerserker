// Renders the logo. `src-tauri/icons/source.svg` is the full mark; below 48 px its thin axes turn into legs and
// claws, so `source-mid.svg` (bigger shield, thicker axes) covers 20-40 px and `source-small.svg`, the shield alone
// as a coin, covers 16 px. Run `pnpm tauri icon src-tauri/icons/source.svg` first for the other icon files, then
// this, which also rebuilds icon.ico and 32x32.png from the smaller marks.
// Usage: node scripts/render-logo.mjs
import { copyFileSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const read = (p) => readFileSync(join(root, p), "utf8");
const render = (svg, size) => new Resvg(svg, { fitTo: { mode: "width", value: size }, font: { loadSystemFonts: false } }).render();

const full = read("src-tauri/icons/source.svg");
const mid = read("src-tauri/icons/source-mid.svg");
const small = read("src-tauri/icons/source-small.svg");
const markFor = (size) => (size <= 16 ? small : size <= 40 ? mid : full);

writeFileSync(join(root, "src-tauri/icons/source-1024.png"), render(full, 1024).asPng());
writeFileSync(join(root, "src-tauri/icons/32x32.png"), render(mid, 32).asPng());
writeFileSync(join(root, "public/logo-512.png"), render(full, 512).asPng());
copyFileSync(join(root, "src-tauri/icons/source.svg"), join(root, "public/logo.svg"));
copyFileSync(join(root, "src-tauri/icons/source-small.svg"), join(root, "public/logo-small.svg"));

/** A 32-bit DIB entry (what Windows expects below 256 px): BGRA rows bottom-up, then the transparency mask. */
function dib(img) {
  const { width: w, height: h } = img;
  const px = img.pixels;
  const maskRow = Math.ceil(w / 32) * 4;
  const out = Buffer.alloc(40 + w * h * 4 + maskRow * h);
  out.writeUInt32LE(40, 0);
  out.writeInt32LE(w, 4);
  out.writeInt32LE(h * 2, 8);
  out.writeUInt16LE(1, 12);
  out.writeUInt16LE(32, 14);
  out.writeUInt32LE(w * h * 4 + maskRow * h, 20);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const s = (y * w + x) * 4;
      const a = px[s + 3];
      // resvg's pixels are premultiplied; the icon wants straight alpha.
      const un = (c) => (a === 0 ? 0 : Math.min(255, Math.round((c * 255) / a)));
      const d = 40 + ((h - 1 - y) * w + x) * 4;
      out[d] = un(px[s + 2]);
      out[d + 1] = un(px[s + 1]);
      out[d + 2] = un(px[s]);
      out[d + 3] = a;
      if (a === 0) out[40 + w * h * 4 + (h - 1 - y) * maskRow + (x >> 3)] |= 0x80 >> (x & 7);
    }
  }
  return out;
}

const entries = [16, 20, 24, 32, 40, 48, 64, 128, 256].map((size) => {
  const img = render(markFor(size), size);
  return { size, data: size >= 256 ? img.asPng() : dib(img) };
});
const dir = Buffer.alloc(6 + entries.length * 16);
dir.writeUInt16LE(1, 2);
dir.writeUInt16LE(entries.length, 4);
let offset = dir.length;
entries.forEach(({ size, data }, i) => {
  const o = 6 + i * 16;
  dir.writeUInt8(size >= 256 ? 0 : size, o);
  dir.writeUInt8(size >= 256 ? 0 : size, o + 1);
  dir.writeUInt16LE(1, o + 4);
  dir.writeUInt16LE(32, o + 6);
  dir.writeUInt32LE(data.length, o + 8);
  dir.writeUInt32LE(offset, o + 12);
  offset += data.length;
});
writeFileSync(join(root, "src-tauri/icons/icon.ico"), Buffer.concat([dir, ...entries.map((e) => e.data)]));
console.log(`source-1024.png, logo-512.png, logo.svg, logo-small.svg, icon.ico (${entries.map((e) => e.size).join(", ")})`);
