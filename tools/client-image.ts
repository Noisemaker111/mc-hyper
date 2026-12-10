// Client screenshots: Xvfb framebuffer (XWD) and probe GL readback (.rgba) to PNG, PNG decode, and pixel diffs for parity.
import { deflateSync, inflateSync } from "node:zlib";

export type Img = { w: number; h: number; rgba: Uint8Array };

/** Xvfb -fbdir writes the screen as an XWD file kept up to date in place; ZPixmap, 32 bpp. */
export function fromXwd(b: Uint8Array): Img {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const u = (i: number) => dv.getUint32(i * 4, false);
  const headerSize = u(0), w = u(4), h = u(5), byteOrder = u(7), bpp = u(11), bpl = u(12), ncolors = u(19);
  if (bpp !== 32) throw new Error(`XWD with ${bpp} bpp is not supported`);
  const red = u(14), blue = u(16); // XWD header: 14 red_mask, 15 green_mask, 16 blue_mask
  const off = headerSize + ncolors * 12;
  const rgba = new Uint8Array(w * h * 4);
  const le = byteOrder === 0;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const p = dv.getUint32(off + y * bpl + x * 4, le);
      const o = (y * w + x) * 4;
      const r = red === 0xff0000 ? (p >>> 16) & 255 : p & 255;
      const bl = blue === 0xff ? p & 255 : (p >>> 16) & 255;
      rgba[o] = r;
      rgba[o + 1] = (p >>> 8) & 255;
      rgba[o + 2] = bl;
      rgba[o + 3] = 255;
    }
  }
  return { w, h, rgba };
}

/** The probe's GL readback: "RGBA" magic, width, height, bottom-up flag, then rows. */
export function fromRaw(b: Uint8Array): Img {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const w = dv.getUint32(4, true), h = dv.getUint32(8, true), bottomUp = dv.getUint32(12, true) === 1;
  const rgba = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    const src = 16 + (bottomUp ? h - 1 - y : y) * w * 4;
    rgba.set(b.subarray(src, src + w * 4), y * w * 4);
  }
  for (let i = 3; i < rgba.length; i += 4) rgba[i] = 255;
  return { w, h, rgba };
}

const CRC = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(b: Uint8Array): number {
  let c = 0xffffffff;
  for (const x of b) c = CRC[(c ^ x) & 255] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type: string, data: Uint8Array): Uint8Array {
  const out = new Uint8Array(12 + data.length);
  const dv = new DataView(out.buffer);
  dv.setUint32(0, data.length);
  out.set(new TextEncoder().encode(type), 4);
  out.set(data, 8);
  dv.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)));
  return out;
}

/** RGBA8 PNG with the Up filter on every row. */
export function encodePng(img: Img): Uint8Array {
  const { w, h, rgba } = img;
  const stride = w * 4;
  const raw = new Uint8Array(h * (stride + 1));
  for (let y = 0; y < h; y++) {
    raw[y * (stride + 1)] = 2;
    const row = rgba.subarray(y * stride, (y + 1) * stride);
    const dst = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    if (y === 0) dst.set(row);
    else {
      const prev = rgba.subarray((y - 1) * stride, y * stride);
      for (let i = 0; i < stride; i++) dst[i] = (row[i] - prev[i]) & 255;
    }
  }
  const ihdr = new Uint8Array(13);
  const dv = new DataView(ihdr.buffer);
  dv.setUint32(0, w);
  dv.setUint32(4, h);
  ihdr.set([8, 6, 0, 0, 0], 8);
  const parts = [new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw, { level: 6 })), chunk("IEND", new Uint8Array())];
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

/** Decodes 8-bit RGBA/RGB PNGs (all five filters), which is what encodePng and most tools write. */
export function decodePng(b: Uint8Array): Img {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let o = 8, w = 0, h = 0, ch = 4;
  const idat: Uint8Array[] = [];
  while (o < b.length) {
    const len = dv.getUint32(o);
    const type = String.fromCharCode(...b.subarray(o + 4, o + 8));
    const data = b.subarray(o + 8, o + 8 + len);
    if (type === "IHDR") {
      w = dv.getUint32(o + 8);
      h = dv.getUint32(o + 12);
      if (data[8] !== 8 || (data[9] !== 6 && data[9] !== 2)) throw new Error("only 8-bit RGB/RGBA PNGs");
      ch = data[9] === 6 ? 4 : 3;
    } else if (type === "IDAT") idat.push(data);
    o += 12 + len;
  }
  const z = new Uint8Array(idat.reduce((n, p) => n + p.length, 0));
  let p = 0;
  for (const d of idat) {
    z.set(d, p);
    p += d.length;
  }
  const raw = inflateSync(z);
  const stride = w * ch;
  const px = new Uint8Array(h * stride);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)];
    const src = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    const cur = px.subarray(y * stride, (y + 1) * stride);
    const prev = y > 0 ? px.subarray((y - 1) * stride, y * stride) : new Uint8Array(stride);
    for (let i = 0; i < stride; i++) {
      const a = i >= ch ? cur[i - ch] : 0, up = prev[i], c = i >= ch ? prev[i - ch] : 0;
      let v = src[i];
      if (f === 1) v += a;
      else if (f === 2) v += up;
      else if (f === 3) v += (a + up) >> 1;
      else if (f === 4) {
        const pp = a + up - c, pa = Math.abs(pp - a), pb = Math.abs(pp - up), pc = Math.abs(pp - c);
        v += pa <= pb && pa <= pc ? a : pb <= pc ? up : c;
      }
      cur[i] = v & 255;
    }
  }
  if (ch === 4) return { w, h, rgba: px };
  const rgba = new Uint8Array(w * h * 4);
  for (let i = 0, j = 0; i < px.length; i += 3, j += 4) {
    rgba[j] = px[i];
    rgba[j + 1] = px[i + 1];
    rgba[j + 2] = px[i + 2];
    rgba[j + 3] = 255;
  }
  return { w, h, rgba };
}

export type Diff = { meanAbs: number; psnr: number; pctOver8: number; pctOver32: number; maxDiff: number };

/** Per-pixel RGB difference; pctOver8 = share of pixels whose largest channel differs by more than 8/255. */
export function diff(a: Img, b: Img, heat?: Img): Diff {
  if (a.w !== b.w || a.h !== b.h) throw new Error(`size mismatch ${a.w}x${a.h} vs ${b.w}x${b.h}`);
  let sum = 0, sq = 0, over8 = 0, over32 = 0, max = 0;
  const n = a.w * a.h;
  for (let i = 0; i < n; i++) {
    let m = 0;
    for (let c = 0; c < 3; c++) {
      const d = Math.abs(a.rgba[i * 4 + c] - b.rgba[i * 4 + c]);
      sum += d;
      sq += d * d;
      if (d > m) m = d;
    }
    if (m > 8) over8++;
    if (m > 32) over32++;
    if (m > max) max = m;
    if (heat) {
      const g = (a.rgba[i * 4] + a.rgba[i * 4 + 1] + a.rgba[i * 4 + 2]) / 12;
      heat.rgba[i * 4] = m > 8 ? Math.min(255, 96 + m * 2) : g;
      heat.rgba[i * 4 + 1] = m > 8 ? 0 : g;
      heat.rgba[i * 4 + 2] = m > 8 ? 0 : g;
      heat.rgba[i * 4 + 3] = 255;
    }
  }
  const mse = sq / (n * 3);
  return {
    meanAbs: +(sum / (n * 3)).toFixed(3),
    psnr: mse === 0 ? Infinity : +(10 * Math.log10((255 * 255) / mse)).toFixed(2),
    pctOver8: +((100 * over8) / n).toFixed(3),
    pctOver32: +((100 * over32) / n).toFixed(3),
    maxDiff: max,
  };
}

export function blank(w: number, h: number): Img {
  return { w, h, rgba: new Uint8Array(w * h * 4) };
}

/** Box-filter downscale by an integer factor (for small committed previews). */
export function shrink(img: Img, f: number): Img {
  const w = Math.floor(img.w / f), h = Math.floor(img.h / f);
  const out = blank(w, h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) for (let c = 0; c < 4; c++) {
    let s = 0;
    for (let dy = 0; dy < f; dy++) for (let dx = 0; dx < f; dx++) s += img.rgba[((y * f + dy) * img.w + x * f + dx) * 4 + c];
    out.rgba[(y * w + x) * 4 + c] = Math.round(s / (f * f));
  }
  return out;
}
