// Samples lit braille dots from a brain-idle frame (RGBA PNG) into src/data/brain-points.json.
// usage: node tools/sample-brain.mjs [frame] [count]
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
const frame = String(process.argv[2] ?? 60).padStart(4, "0");
const COUNT = Number(process.argv[3] ?? 600);
const W = 3360, H = 1920;
const raw = execFileSync("magick", [`public/tui/brain-idle/f${frame}.png`, "-depth", "8", "rgba:-"], { maxBuffer: 1 << 29 });
const lit = (x, y) => raw[(y * W + x) * 4 + 3] > 110;
const seen = new Uint8Array(W * H);
const dots = [];
for (let y = 440; y < 1400; y++) for (let x = 1150; x < 2220; x++) {
  if (seen[y * W + x] || !lit(x, y)) continue;
  const st = [[x, y]]; seen[y * W + x] = 1;
  let n = 0, sx = 0, sy = 0, r = 0, g = 0, b = 0;
  while (st.length) {
    const [cx, cy] = st.pop(); const o = (cy * W + cx) * 4;
    n++; sx += cx; sy += cy; r += raw[o]; g += raw[o + 1]; b += raw[o + 2];
    for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
      const nx = cx + dx, ny = cy + dy;
      if (nx < 0 || ny < 0 || nx >= W || ny >= H || seen[ny * W + nx] || !lit(nx, ny)) continue;
      seen[ny * W + nx] = 1; st.push([nx, ny]);
    }
  }
  if (n < 12 || n > 400) continue;
  dots.push([Math.round(sx / n), Math.round(sy / n), Math.round(r / n), Math.round(g / n), Math.round(b / n)]);
}
// deterministic shuffle, take COUNT
let s = 12345; const rnd = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
for (let i = dots.length - 1; i > 0; i--) { const j = Math.floor(rnd() * (i + 1)); [dots[i], dots[j]] = [dots[j], dots[i]]; }
const pts = dots.slice(0, COUNT);
const xs = dots.map((d) => d[0]), ys = dots.map((d) => d[1]);
console.log("total dots", dots.length, "bbox", Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys));
writeFileSync("src/data/brain-points.json", JSON.stringify({ w: W, h: H, pts }));
