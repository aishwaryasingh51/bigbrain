#!/usr/bin/env python3
"""High-res TUI clips and stills for the promo video (video/public/tui/).

    pip install pillow numpy
    python3 tools/render-media/reel_assets.py [--only name,name] [--scale 2.4] [--bins DIR]

Plays the scripted synthetic session (tui/examples/render_frames.rs) at 60 fps,
then renders each time slice as a PNG sequence with 24x48 px cells (a 140x40
frame is 3360x1920). Each clip lands in video/public/tui/<name>/f0000.png with a
manifest.json; stills go to video/public/tui/stills/. "brain-*" clips are RGBA:
only the braille cells (brain tissue, axons, stars) on a transparent background.
Set CARGO_TARGET_DIR to keep a private cargo target. Output is gitignored.
"""
import json, multiprocessing as mp, os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
OUT = os.path.join(ROOT, "video", "public", "tui")
FPS = 60
SCALE = "2.4"
if "--scale" in sys.argv:
    SCALE = sys.argv[sys.argv.index("--scale") + 1]
os.environ["BB_CELL_SCALE"] = SCALE
sys.path.insert(0, HERE)
import render  # noqa: E402  (reads BB_CELL_SCALE at import)

# name: (scene, start s, end s, rgba brain only?)
CLIPS = {
    "idle-prompt":   ("reel", 0.0, 2.4, False),   # typed prompt, Enter, hairline sweep into Thinking
    "thinking":      ("reel", 2.0, 10.0, False),  # comet spark, 3 axons, pulses, bulbs (8 s)
    "answer-morph":  ("reel", 10.0, 12.6, False), # 13-step morph to compact header, answer streams
    "answer-scroll": ("reel", 12.4, 13.8, False), # quick scroll, scrollbar
    "disagreement":  ("reel", 13.8, 16.0, False), # Tab: chip expands to side-by-side cards
    "peek":          ("reel", 16.0, 17.8, False), # ^p peek overlay
    "approval-risky": ("safety", 0.3, 3.9, False), # git push bar, Esc, a, a (second press confirms)
    "help":          ("safety", 5.7, 7.4, False), # ? help card
    "fallback-default": ("demo", 0.5, 3.5, False),
    "fallback-ascii":   ("ascii", 0.5, 3.5, False),
    "brain-idle":    ("reel", 0.0, 2.0, True),
    "brain-thinking": ("reel", 2.0, 10.0, True),
}
# name: (scene, time s, rgba?)
STILLS = {
    "idle": ("reel", 0.3, False), "typed": ("reel", 1.8, False), "thinking": ("reel", 6.7, False),
    "answering": ("reel", 11.7, False), "disagreement": ("reel", 15.5, False), "peek": ("reel", 17.0, False),
    "approval": ("safety", 1.6, False), "approval-confirm": ("safety", 2.6, False), "help": ("safety", 7.0, False),
    "fallback-default": ("demo", 2.0, False), "fallback-ascii": ("ascii", 2.0, False),
    "fallback-static": ("static", 0.0, False), "brain-thinking": ("reel", 6.7, True),
}

FR = {}  # scene -> list of frames (shared with forked workers)


def sh(cmd, **kw):
    print("+", " ".join(cmd), flush=True)
    subprocess.run(cmd, check=True, **kw)


def capture(bins):
    sh(["cargo", "build", "--release", "--example", "render_frames"], cwd=os.path.join(ROOT, "tui"))
    tgt = os.environ.get("CARGO_TARGET_DIR") or os.path.join(ROOT, "tui", "target")
    exe = os.path.join(tgt, "release", "examples", "render_frames")
    for sc in ("reel", "safety", "demo", "ascii", "static"):
        p = os.path.join(bins, sc + ".bin")
        if not os.path.exists(p):
            sh([exe, sc, p, str(FPS)])


def job(a):
    scene, idx, path, rgba = a
    c, r, cells = FR[scene][idx]
    im = render.render_rgba(c, r, cells) if rgba else render.render(c, r, cells)
    im.save(path, compress_level=3)
    return im.size


def main():
    only = set(sys.argv[sys.argv.index("--only") + 1].split(",")) if "--only" in sys.argv else None
    bins = sys.argv[sys.argv.index("--bins") + 1] if "--bins" in sys.argv else tempfile.mkdtemp(prefix="bb-reel-")
    os.makedirs(bins, exist_ok=True)
    capture(bins)
    for sc in ("reel", "safety", "demo", "ascii", "static"):
        FR[sc] = list(render.read_frames(os.path.join(bins, sc + ".bin")))
    jobs, manifest = [], {}
    os.makedirs(os.path.join(OUT, "stills"), exist_ok=True)
    for name, (sc, t, rgba) in STILLS.items():
        if only and name not in only and "stills" not in only:
            continue
        i = min(round(t * FPS), len(FR[sc]) - 1)
        jobs.append((sc, i, os.path.join(OUT, "stills", f"{name}{'-alpha' if rgba else ''}.png"), rgba))
    for name, (sc, a, b, rgba) in CLIPS.items():
        if only and name not in only:
            continue
        d = os.path.join(OUT, name)
        shutil.rmtree(d, ignore_errors=True)
        os.makedirs(d)
        i0, i1 = round(a * FPS), min(round(b * FPS), len(FR[sc]))
        for n, i in enumerate(range(i0, i1)):
            jobs.append((sc, i, os.path.join(d, f"f{n:04d}.png"), rgba))
        manifest[name] = {"frames": i1 - i0, "fps": FPS, "alpha": rgba}
    with mp.get_context("fork").Pool() as pool:
        sizes = pool.map(job, jobs, chunksize=8)
    w, h = sizes[0]
    for m in manifest.values():
        m.update(width=w, height=h)
    mp_ = os.path.join(OUT, "manifest.json")
    old = json.load(open(mp_)) if os.path.exists(mp_) else {}
    old.update(manifest)
    json.dump(old, open(mp_, "w"), indent=1, sort_keys=True)
    print(f"{len(jobs)} images, {w}x{h}")


if __name__ == "__main__":
    main()
