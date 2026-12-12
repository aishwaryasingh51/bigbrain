# Big Brain reel (Remotion)

    npm install
    npm run assets        # regenerate public/tui/ (needs cargo, pillow, numpy; ~40 s, ~480 MB, gitignored)
    npm run studio        # preview
    npm run test-render   # 6 s proof to out/test.mp4
    npm run render        # Reel composition to out/reel.mp4

Reel length: `REEL_FRAMES` in `src/lib/theme.ts` (2520 = 42 s at 60 fps).
Blocks live in `src/lib/`: Starfield, Card, GlassTerminal, Camera, TuiClip.
Clip timings are the `CLIPS` table in `tools/render-media/reel_assets.py`;
`public/tui/manifest.json` lists frames, fps and size per clip.
