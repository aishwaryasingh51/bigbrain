#!/usr/bin/env python3
"""Regenerate every image under docs/media/ (stills, GIFs, MP4, social preview).

    pip install pillow numpy      # once
    python3 tools/render-media/build.py [--only hero,safety,fallbacks,stills]

Needs cargo and ffmpeg on PATH. Frames come from the real UI, played through a
scripted synthetic session (tui/examples/render_frames.rs): nothing here is a
screen recording, and no real prompts, paths or names appear in any frame.
"""
import os, shutil, subprocess, sys, tempfile
import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
OUT = os.path.join(ROOT, "docs", "media")
sys.path.insert(0, HERE)
import render  # noqa: E402

FPS = 24
BG = (11, 10, 16)
# Hero frame indices used for the stills (24 fps timeline of the hero scene).
STILLS = {"idle": 38, "thinking": 88, "answering": 255, "disagreement": 285, "peek": 316}
SAFETY_STILLS = {"approval": 70, "help": 175}


def run(cmd, **kw):
    print("+", " ".join(cmd))
    subprocess.run(cmd, check=True, **kw)


def build_example():
    run(["cargo", "build", "--release", "--example", "render_frames"], cwd=os.path.join(ROOT, "tui"))


def example_path():
    tgt = os.environ.get("CARGO_TARGET_DIR") or os.path.join(ROOT, "tui", "target")
    return os.path.join(tgt, "release", "examples", "render_frames")


def capture(scene, tmp):
    p = os.path.join(tmp, scene + ".bin")
    run([example_path(), scene, p, str(FPS)])
    return p


def frames(binpath):
    return [render.render(c, r, cells) for c, r, cells in render.read_frames(binpath)]


def save_seq(imgs, d, width):
    os.makedirs(d, exist_ok=True)
    for i, im in enumerate(imgs):
        h = round(im.height * width / im.width)
        im.resize((width, h), Image.LANCZOS).save(os.path.join(d, f"f{i:04d}.png"))


def gif(seq_dir, out, fps=FPS, out_fps=None):
    pal = os.path.join(seq_dir, "palette.png")
    src = ["-framerate", str(fps), "-i", os.path.join(seq_dir, "f%04d.png")]
    pre = f"fps={out_fps}," if out_fps else ""
    run(["ffmpeg", "-y", "-v", "error", *src, "-vf", pre + "palettegen=stats_mode=diff:max_colors=128", pal])
    run(["ffmpeg", "-y", "-v", "error", *src, "-i", pal, "-lavfi",
         (f"[0:v]fps={out_fps}[x];[x]" if out_fps else "[0:v]") + "[1:v]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle", "-loop", "0", out])


def mp4(seq_dir, out, fps=FPS):
    run(["ffmpeg", "-y", "-v", "error", "-framerate", str(fps), "-i", os.path.join(seq_dir, "f%04d.png"),
         "-c:v", "libx264", "-crf", "20", "-preset", "slow", "-pix_fmt", "yuv420p", "-movflags", "+faststart", out])


def loop_blend(imgs, n=10):
    """Fade the last n frames into the first n so the loop closes without a jump."""
    out = list(imgs)
    N = len(imgs)
    for i in range(n):
        a = (i + 1) / n
        j = N - n + i
        out[j] = Image.blend(imgs[j], imgs[i], a)
    return out


def font(size):
    for p in ("~/Library/Fonts/JetBrainsMono-Regular.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
              "/System/Library/Fonts/Menlo.ttc"):
        p = os.path.expanduser(p)
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()


def build_hero(tmp, raw):
    imgs = loop_blend(raw)
    d = os.path.join(tmp, "hero_gif")
    save_seq(imgs, d, 920)
    gif(d, os.path.join(OUT, "hero.gif"), FPS, out_fps=20)
    d2 = os.path.join(tmp, "hero_mp4")
    save_seq(imgs, d2, 1400)
    mp4(d2, os.path.join(OUT, "hero.mp4"))
    return imgs


def build_safety(tmp):
    imgs = frames(capture("safety", tmp))
    d = os.path.join(tmp, "safety_gif")
    save_seq(imgs, d, 1000)
    gif(d, os.path.join(OUT, "safety-ux.gif"), FPS)
    return imgs


def labelled(im, text, w):
    h = round(im.height * w / im.width)
    im = im.resize((w, h), Image.LANCZOS)
    canvas = Image.new("RGB", (w, h + 34), BG)
    canvas.paste(im, (0, 34))
    ImageDraw.Draw(canvas).text((14, 8), text, fill=(150, 144, 170), font=font(16))
    return canvas


def build_fallbacks(tmp):
    a = frames(capture("demo", tmp))
    b = frames(capture("ascii", tmp))
    n = min(len(a), len(b))
    out = []
    for i in range(n):
        l = labelled(a[i], "default (truecolor, animated)", 640)
        r = labelled(b[i], "--ascii (animated, plain glyphs)", 640)
        c = Image.new("RGB", (l.width + r.width + 6, l.height), (40, 36, 52))
        c.paste(l, (0, 0)); c.paste(r, (l.width + 6, 0))
        out.append(c)
    d = os.path.join(tmp, "fb_gif")
    save_seq(out, d, 1286)
    gif(d, os.path.join(OUT, "fallbacks.gif"), FPS)
    return out


def build_stills(hero, safety, tmp):
    for name, i in STILLS.items():
        hero[i].save(os.path.join(OUT, f"tui-{name}.png"), optimize=True)
    for name, i in SAFETY_STILLS.items():
        safety[i].save(os.path.join(OUT, f"tui-{name}.png"), optimize=True)
    # 2x2 grid: idle, thinking with spark and limbs, answering with the
    # disagreement chip and scrollbar, and the approval bar.
    panels = [("Idle", "idle"), ("Thinking: spark and limbs", "thinking"),
              ("Answering: chip and scrollbar", "answering"), ("Approval bar: risky needs two presses", "approval")]
    imgs = {"idle": hero[STILLS["idle"]], "thinking": hero[STILLS["thinking"]],
            "answering": hero[STILLS["answering"]], "approval": safety[SAFETY_STILLS["approval"]]}
    w, h = 1400, 800
    pad, cap = 24, 44
    grid = Image.new("RGB", (2 * w + 3 * pad, 2 * (h + cap) + 3 * pad), (20, 18, 28))
    dr = ImageDraw.Draw(grid)
    for k, (title, key) in enumerate(panels):
        x = pad + (k % 2) * (w + pad)
        y = pad + (k // 2) * (h + cap + pad)
        dr.text((x + 6, y + 8), title, fill=(190, 184, 205), font=font(24))
        grid.paste(imgs[key], (x, y + cap))
    grid.save(os.path.join(OUT, "tui-grid.png"), optimize=True)
    # Social preview, 1280x640: the whole cortex and stem, a gradient line, the tagline.
    from PIL import ImageChops, ImageFilter
    cw, ch = render.CW, render.CH
    crop = hero[14].crop((24 * cw, 4 * ch, 116 * cw, 30 * ch))  # 920x520
    crop = crop.resize((828, 468), Image.LANCZOS)
    bloom = crop.filter(ImageFilter.GaussianBlur(10)).point(lambda v: max(0, int((v - 30) * 0.9)))
    crop = ImageChops.screen(crop, bloom)
    sp = Image.new("RGB", (1280, 640), BG)
    sp.paste(crop, ((1280 - crop.width) // 2, 14))
    stops = [(224, 122, 95), (180, 160, 229), (108, 180, 238)]
    W = 640
    line = np.zeros((3, W, 3), np.float32)
    for x in range(W):
        u = x / (W - 1)
        c0, c1, t = (stops[0], stops[1], u * 2) if u < 0.5 else (stops[1], stops[2], u * 2 - 1)
        fade = min(1.0, u / 0.12, (1 - u) / 0.12)
        line[:, x] = [(c0[i] + (c1[i] - c0[i]) * t) * fade + BG[i] * (1 - fade) for i in range(3)]
    sp.paste(Image.fromarray(line.astype(np.uint8)), (320, 500))
    d = ImageDraw.Draw(sp)
    f = font(26)
    text = "Two AI halves. One chat box. One living brain."
    tw = d.textlength(text, font=f)
    d.text(((1280 - tw) / 2, 540), text, fill=(230, 222, 234), font=f)
    sp.save(os.path.join(OUT, "social-preview.png"), optimize=True)


def main():
    only = None
    if "--only" in sys.argv:
        only = set(sys.argv[sys.argv.index("--only") + 1].split(","))
    want = lambda k: only is None or k in only
    os.makedirs(OUT, exist_ok=True)
    build_example()
    tmp = tempfile.mkdtemp(prefix="bb-media-")
    try:
        hero_raw = frames(capture("hero", tmp)) if want("stills") or want("hero") else None
        if want("hero"):
            build_hero(tmp, hero_raw)
        safety = None
        if want("safety") or want("stills"):
            safety = build_safety(tmp) if want("safety") else frames(capture("safety", tmp))
        if want("fallbacks"):
            build_fallbacks(tmp)
        if want("stills"):
            build_stills(hero_raw, safety, tmp)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
