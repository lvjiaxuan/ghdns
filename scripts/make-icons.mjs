// 生成应用图标源图与三态托盘图标（纯 Node，无依赖）：
//   pnpm icons  →  src-tauri/icons/source.png、tray-idle.png、tray-active.png、tray-error.png
// 应用图标随后用 `pnpm tauri icon src-tauri/icons/source.png` 生成各尺寸。
import { deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const iconsDir = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "icons");

// ---------- 最小 PNG 编码器（RGBA 8bit） ----------
const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}
function encodePng(width, height, rgba) {
  const raw = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (width * 4 + 1)] = 0; // filter: none
    Buffer.from(rgba.buffer, y * width * 4, width * 4).copy(raw, y * (width * 4 + 1) + 1);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // color type: RGBA
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

// ---------- 4 倍超采样绘制，再盒式降采样抗锯齿 ----------
function render(size, draw) {
  const ss = 4;
  const n = size * ss;
  const hi = new Float32Array(n * n * 4);
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      const px = x + 0.5;
      const py = y + 0.5;
      const [r, g, b, a] = draw(px / n, py / n, 1 / n);
      const i = (y * n + x) * 4;
      hi[i] = r * a;
      hi[i + 1] = g * a;
      hi[i + 2] = b * a;
      hi[i + 3] = a;
    }
  }
  const out = new Uint8Array(size * size * 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let r = 0,
        g = 0,
        b = 0,
        a = 0;
      for (let sy = 0; sy < ss; sy++) {
        for (let sx = 0; sx < ss; sx++) {
          const i = ((y * ss + sy) * n + (x * ss + sx)) * 4;
          r += hi[i];
          g += hi[i + 1];
          b += hi[i + 2];
          a += hi[i + 3];
        }
      }
      const o = (y * size + x) * 4;
      if (a > 0) {
        out[o] = Math.round(r / a);
        out[o + 1] = Math.round(g / a);
        out[o + 2] = Math.round(b / a);
      }
      out[o + 3] = Math.round((a / (ss * ss)) * 255);
    }
  }
  return out;
}

const smooth = (edge, w) => {
  const t = Math.min(Math.max(edge / w, 0), 1);
  return t * t * (3 - 2 * t);
};
const insideRoundRect = (u, v, cx, cy, hx, hy, radius, e) => {
  const dx = Math.abs(u - cx) - (hx - radius);
  const dy = Math.abs(v - cy) - (hy - radius);
  const outside = Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) - radius;
  return smooth(-outside, e);
};
const insideCircle = (u, v, cx, cy, r, e) => smooth(r - Math.hypot(u - cx, v - cy), e);
const mix = (a, b, t) => a + (b - a) * t;

// ---------- 应用图标：深色圆角方块 + 青绿三横条 + 绿点 ----------
function drawApp(u, v, e) {
  const bg = [16, 24, 32];
  const shape = insideRoundRect(u, v, 0.5, 0.5, 0.46, 0.46, 0.2, e);
  let r = bg[0],
    g = bg[1],
    b = bg[2];
  const accent = [45, 212, 191];
  // 三条由长到短的横条，像一张按延迟排好序的列表
  for (const [y0, x0, x1] of [
    [0.36, 0.26, 0.74],
    [0.5, 0.26, 0.62],
    [0.64, 0.26, 0.5],
  ]) {
    const t = insideRoundRect(u, v, (x0 + x1) / 2, y0, (x1 - x0) / 2, 0.045, 0.045, e);
    r = mix(r, accent[0], t);
    g = mix(g, accent[1], t);
    b = mix(b, accent[2], t);
  }
  const dot = insideCircle(u, v, 0.7, 0.64, 0.07, e);
  r = mix(r, 34, dot);
  g = mix(g, 197, dot);
  b = mix(b, 94, dot);
  return [r, g, b, shape];
}

// ---------- 托盘图标：实心圆 + 深色描边，三种状态换色 ----------
function drawTray(hex) {
  const c = [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16)];
  return (u, v, e) => {
    const ring = insideCircle(u, v, 0.5, 0.5, 0.5, e);
    const fill = insideCircle(u, v, 0.5, 0.5, 0.4, e);
    const r = mix(20, c[0], fill);
    const g = mix(24, c[1], fill);
    const b = mix(30, c[2], fill);
    return [r, g, b, ring];
  };
}

mkdirSync(iconsDir, { recursive: true });
writeFileSync(join(iconsDir, "source.png"), encodePng(1024, 1024, render(1024, drawApp)));
writeFileSync(join(iconsDir, "tray-idle.png"), encodePng(64, 64, render(64, drawTray("#8a919c"))));
writeFileSync(join(iconsDir, "tray-active.png"), encodePng(64, 64, render(64, drawTray("#2dd4bf"))));
writeFileSync(join(iconsDir, "tray-error.png"), encodePng(64, 64, render(64, drawTray("#ef4444"))));
console.log("icons written to", iconsDir);
