#!/usr/bin/env python3
"""Turn raw cell-grid frames from `render_frames` (tui/examples) into PNGs.

    python3 render.py frames.bin outdir [--scale 1] [--only 0,50,99]

Needs: pip install pillow numpy. Each terminal cell becomes 10x20 px (x scale).
Braille and block glyphs are drawn procedurally so no font has to ship them;
other glyphs come from a monospace font (set BB_FONT / BB_FONT_BOLD to override).
"""
import os, struct, sys
import numpy as np
from PIL import Image, ImageDraw, ImageFont

# BB_CELL_SCALE=2.4 renders 24x48 px cells (a 140-column frame is 3360 px wide).
CELL_SCALE = float(os.environ.get("BB_CELL_SCALE", "1"))
CW, CH = round(10 * CELL_SCALE), round(20 * CELL_SCALE)
FONT_CANDIDATES = [
    "~/Library/Fonts/JetBrainsMono-Regular.ttf",
    "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
    "/System/Library/Fonts/Menlo.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
]
BOLD_CANDIDATES = [
    "~/Library/Fonts/JetBrainsMono-Bold.ttf",
    "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Bold.ttf",
    "/System/Library/Fonts/Menlo.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
]
FALLBACKS = [
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/System/Library/Fonts/Apple Symbols.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
]


def _load(cands, size, env=None):
    for p in ([os.environ[env]] if env and env in os.environ else []) + cands:
        p = os.path.expanduser(p)
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()


SIZE = 16.6 * CELL_SCALE
REG = _load(FONT_CANDIDATES, SIZE, "BB_FONT")
BOLD = _load(BOLD_CANDIDATES, SIZE, "BB_FONT_BOLD")
FALL = [_load([p], SIZE) for p in FALLBACKS if os.path.exists(p)]
_NOTDEF = bytes(REG.getmask("\U0010fffe"))

SS = 4  # supersampling for procedural shapes
_cache = {}


def _dots(code):
    m = np.zeros((CH * SS, CW * SS), np.float32)
    bits = [(0, 0, 0x01), (0, 1, 0x02), (0, 2, 0x04), (1, 0, 0x08), (1, 1, 0x10), (1, 2, 0x20), (0, 3, 0x40), (1, 3, 0x80)]
    yy, xx = np.mgrid[0:CH * SS, 0:CW * SS]
    for cx, cy, b in bits:
        if code & b:
            px = (cx * 0.5 + 0.25) * CW * SS
            py = (cy * 0.25 + 0.125) * CH * SS
            m = np.maximum(m, (((xx - px) ** 2 + (yy - py) ** 2) <= (1.9 * CELL_SCALE * SS) ** 2).astype(np.float32))
    return m.reshape(CH, SS, CW, SS).mean(axis=(1, 3))


def _block(ch):
    m = np.zeros((CH, CW), np.float32)
    o = ord(ch)
    if 0x2581 <= o <= 0x2587:
        h = round(CH * (o - 0x2580) / 8); m[CH - h:, :] = 1
    elif ch == "█": m[:] = 1
    elif ch == "▀": m[:CH // 2, :] = 1
    elif ch == "▄": m[CH // 2:, :] = 1
    elif ch == "▌": m[:, :CW // 2] = 1
    elif ch == "▐": m[:, CW // 2:] = 1
    elif 0x2589 <= o <= 0x258f:
        w = round(CW * (0x2590 - o) / 8); m[:, :w] = 1
    elif ch == "░": m[:] = 0.25
    elif ch == "▒": m[:] = 0.5
    elif ch == "▓": m[:] = 0.75
    else:
        return None
    return m


def glyph(sym, bold):
    key = (sym, bold)
    if key in _cache:
        return _cache[key]
    w = 2 if len(sym) == 1 and _wide(sym) else 1
    m = None
    if len(sym) == 1:
        o = ord(sym)
        if 0x2800 <= o <= 0x28FF:
            m = _dots(o - 0x2800)
        else:
            m = _block(sym)
    if m is None:
        font = BOLD if bold else REG
        if bytes(font.getmask(sym)) == _NOTDEF:
            for f in FALL:
                if bytes(f.getmask(sym)) != bytes(f.getmask("\U0010fffe")):
                    font = f
                    break
        img = Image.new("L", (CW * w, CH), 0)
        ImageDraw.Draw(img).text((CW * w / 2, CH / 2 + 1), sym, fill=255, font=font, anchor="mm")
        m = np.asarray(img, np.float32) / 255.0
    _cache[key] = (m, w)
    return _cache[key]


def _wide(ch):
    import unicodedata
    return unicodedata.east_asian_width(ch) in ("W", "F")


def read_frames(path):
    with open(path, "rb") as f:
        data = f.read()
    pos = 0
    while pos < len(data):
        cols, rows = struct.unpack_from("<HH", data, pos); pos += 4
        cells = []
        for _ in range(cols * rows):
            fr, fg, fb, br, bg, bb, bold, n = data[pos:pos + 8]; pos += 8
            sym = data[pos:pos + n].decode("utf-8", "replace"); pos += n
            cells.append((sym, (fr, fg, fb), (br, bg, bb), bold))
        yield cols, rows, cells


def render(cols, rows, cells):
    bg = np.array([c[2] for c in cells], np.uint8).reshape(rows, cols, 3)
    img = np.repeat(np.repeat(bg, CH, 0), CW, 1).astype(np.float32)
    for i, (sym, fg, _b, bold) in enumerate(cells):
        if not sym or sym == " ":
            continue
        m, w = glyph(sym, bool(bold))
        y, x = divmod(i, cols)
        x0, y0 = x * CW, y * CH
        x1 = min(x0 + CW * w, cols * CW)
        mm = m[:, : x1 - x0, None]
        reg = img[y0:y0 + CH, x0:x1]
        reg += (np.array(fg, np.float32) - reg) * mm
    return Image.fromarray(img.clip(0, 255).astype(np.uint8))


def is_braille(sym):
    return len(sym) == 1 and 0x2800 < ord(sym) <= 0x28FF


def render_rgba(cols, rows, cells, keep=is_braille):
    """Only the cells whose symbol passes `keep`, glyph coverage as alpha, no background."""
    rgba = np.zeros((rows * CH, cols * CW, 4), np.float32)
    for i, (sym, fg, _b, bold) in enumerate(cells):
        if not sym or sym == " " or not keep(sym):
            continue
        m, w = glyph(sym, bool(bold))
        y, x = divmod(i, cols)
        x0, y0 = x * CW, y * CH
        x1 = min(x0 + CW * w, cols * CW)
        mm = m[:, : x1 - x0]
        reg = rgba[y0:y0 + CH, x0:x1]
        a = reg[..., 3:4]
        na = np.maximum(a, mm[..., None])
        reg[..., :3] = np.where(mm[..., None] >= a, np.array(fg, np.float32), reg[..., :3])
        reg[..., 3:4] = na
    rgba[..., 3] *= 255
    return Image.fromarray(rgba.clip(0, 255).astype(np.uint8), "RGBA")


def main():
    a = sys.argv[1:]
    src, out = a[0], a[1]
    scale = float(a[a.index("--scale") + 1]) if "--scale" in a else 1.0
    only = set(map(int, a[a.index("--only") + 1].split(","))) if "--only" in a else None
    os.makedirs(out, exist_ok=True)
    for n, (cols, rows, cells) in enumerate(read_frames(src)):
        if only is not None and n not in only:
            continue
        im = render(cols, rows, cells)
        if scale != 1.0:
            im = im.resize((int(im.width * scale), int(im.height * scale)), Image.LANCZOS)
        im.save(os.path.join(out, f"f{n:04d}.png"))


if __name__ == "__main__":
    main()
