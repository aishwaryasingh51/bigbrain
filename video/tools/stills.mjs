// usage: node tools/stills.mjs <outdir> <frame,frame,...>   (renders reel frames to PNG, bundling once)
import { bundle } from "@remotion/bundler";
import { renderStill, selectComposition } from "@remotion/renderer";
import path from "node:path";
const [outDir, list] = process.argv.slice(2);
const frames = list.split(",").map(Number);
const serveUrl = await bundle({ entryPoint: path.resolve("src/index.ts"), publicDir: path.resolve("public") });
const comp = await selectComposition({ serveUrl, id: "Reel" });
for (const f of frames) {
  const t = Date.now();
  await renderStill({ composition: comp, serveUrl, frame: f, output: path.join(outDir, `f${String(f).padStart(4, "0")}.png`), imageFormat: "png", timeoutInMS: 120000 });
  console.log("frame", f, Date.now() - t, "ms");
}
