#!/usr/bin/env python3
"""Synthesize the Big Brain reel soundtrack from cues.json.

Usage: PYTHONPATH=<dir with numpy+scipy> python3 gen_audio.py [outdir]
Output: soundtrack.wav (48kHz stereo, 42.000s, -14 LUFS / -1 dBTP) next to this file.
Two buses (musical bed, SFX 5 dB lower) share one stereo hall reverb.
"""
import json, os, subprocess, sys, tempfile, wave
import numpy as np
from scipy import signal

HERE = os.path.dirname(os.path.abspath(__file__))
SR, FPS, DUR = 48000, 60, 42.0
N = int(SR * DUR)
cues = {c["name"]: c for c in json.load(open(os.path.join(HERE, "cues.json")))["cues"]}
rng = np.random.default_rng(7)
T = np.arange(N) / SR
bed = np.zeros((2, N))
sfx = np.zeros((2, N))
SFX_DB = -5.0


def fr(f): return f / FPS


def note(name):
    base = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}[name[0]]
    i = 1
    if name[i] == "#": base += 1; i += 1
    elif name[i] == "b": base -= 1; i += 1
    return 440.0 * 2 ** ((12 * (int(name[i:]) + 1) + base - 69) / 12)


def add(bus, sig, t0, pan=0.0, gain=1.0):
    """Mix mono sig into bus at t0 seconds; pan -1..1, equal power."""
    i = int(t0 * SR)
    if i >= N: return
    s = sig[: N - i]
    th = (pan + 1) * np.pi / 4
    bus[0, i:i + len(s)] += s * gain * np.cos(th)
    bus[1, i:i + len(s)] += s * gain * np.sin(th)


def env(n, a, tau):
    t = np.arange(n) / SR
    return np.minimum(t / max(a, 1e-4), 1) * np.exp(-t / tau)


def lp(x, fc, order=2):
    b, a = signal.butter(order, fc / (SR / 2)); return signal.lfilter(b, a, x)


def hp(x, fc, order=2):
    b, a = signal.butter(order, fc / (SR / 2), "high"); return signal.lfilter(b, a, x)


def smooth(x, a): return signal.lfilter([1 - a], [1, -a], x)
def sstep(x): x = np.clip(x, 0, 1); return x * x * (3 - 2 * x)
def tri(ph): return 2 / np.pi * np.arcsin(np.sin(ph))


def velvet(f, dur=2.4, tau=0.8):
    """Rhodes/celesta-like tone: mostly sine, tiny FM (index 0.3), 28ms attack, LP 3kHz."""
    t = np.arange(int(dur * SR)) / SR
    e = env(len(t), 0.028, tau)
    mod = 0.3 * np.sin(2 * np.pi * f * t) * np.exp(-t / (tau * 0.4))
    x = np.sin(2 * np.pi * f * t + mod) + 0.12 * np.sin(2 * np.pi * 2 * f * t) * np.exp(-t / (tau * 0.5))
    return lp(x * e, 3000) * 0.6


def noise_sweep(dur, f0, f1, a=0.01, tau=0.3, blocks=24):
    n = int(dur * SR); x = rng.standard_normal(n); out = np.zeros(n)
    edges = np.linspace(0, n, blocks + 1, dtype=int)
    fs = np.geomspace(f0, f1, blocks)
    for k in range(blocks):
        w = fs[k] / (SR / 2)
        b, aa = signal.butter(2, [max(w * 0.8, 1e-4), min(w * 1.25, 0.99)], "bandpass")
        out[edges[k]:edges[k + 1]] = signal.lfilter(b, aa, x[edges[k]:edges[k + 1]])
    return out / (np.max(np.abs(out)) + 1e-9) * env(n, a, tau)


def click(f=2400, tau=0.012, dur=0.12):
    n = int(dur * SR); x = rng.standard_normal(n)
    b, a = signal.butter(2, [f * 0.6 / (SR / 2), min(f * 1.6 / (SR / 2), 0.99)], "bandpass")
    return signal.lfilter(b, a, x) * env(n, 0.0005, tau) * 3


def thump(f=60, dur=0.5, tau=0.14):
    t = np.arange(int(dur * SR)) / SR
    return np.sin(2 * np.pi * (f + 40 * np.exp(-t / 0.03)) * t) * env(len(t), 0.004, tau)


def thock(f0):
    """Soft woody key thock: damped low body plus LP noise (<1.4kHz)."""
    n = int(0.09 * SR); t = np.arange(n) / SR
    body = np.sin(2 * np.pi * f0 * t) * env(n, 0.002, 0.022)
    nz = lp(rng.standard_normal(n), 1400) * env(n, 0.001, 0.012) * 1.5
    return lp(body + nz, 1400)


def C(n): return fr(cues[n]["frame"])


# ---------- harmony (frame ranges, notes low to high, bass root) ----------
PROG = [
    (0,    660,  "Dm9",    ["D3", "F3", "A3", "C4", "E4"], "D2"),
    (660,  900,  "BbMaj7", ["D3", "F3", "A3", "D4", "Bb3"], "Bb1"),
    (900,  1140, "C6/9",   ["D3", "G3", "A3", "D4", "E4"], "C2"),
    (1140, 1290, "Dm9",    ["D3", "F3", "A3", "C4", "E4"], "D2"),
    (1290, 1440, "Fmaj7",  ["C3", "F3", "A3", "C4", "E4"], "F1"),
    (1440, 1710, "Gm9",    ["D3", "F3", "A3", "Bb3", "D4"], "G1"),
    (1710, 1980, "A7sus4", ["D3", "E3", "G3", "A3", "D4"], "A1"),
    (1980, 2070, "BbMaj7", ["D3", "F3", "A3", "D4", "Bb3"], "Bb1"),
    (2070, 2160, "C",      ["E3", "G3", "C4", "E4", "G4"], "C2"),
    (2160, 2250, "Dm",     ["D3", "F3", "A3", "D4", "F4"], "D2"),
    (2250, 2520, "Dadd9",  ["D3", "F#3", "A3", "D4", "E4"], "D2"),
]
H = 0.9  # crossfade half-width, seconds


def windows():
    for k, (s, e, name, notes, root) in enumerate(PROG):
        s_, e_ = fr(s), fr(e)
        w = np.ones(N)
        if k > 0: w *= sstep((T - (s_ - H)) / (2 * H))
        if k < len(PROG) - 1: w *= 1 - sstep((T - (e_ - H)) / (2 * H))
        yield k, w, notes, root


def voices(freqs, w):
    """Detuned sine+triangle voices, only rendered where the window is active."""
    idx = np.nonzero(w > 1e-4)[0]
    if not len(idx): return np.zeros(N)
    t = T[idx[0]:idx[-1] + 1]; x = np.zeros(len(t))
    for f in freqs:
        for i, d in enumerate((-7, 0, 6)):
            ph = 2 * np.pi * f * 2 ** (d / 1200) * t + i
            x += (np.sin(ph) + 0.5 * tri(ph + 0.7)) / 3
    out = np.zeros(N); out[idx[0]:idx[-1] + 1] = x / len(freqs)
    return out * w


pad_raw = np.zeros(N); sub_raw = np.zeros(N); WIN = []
for k, w, notes, root in windows():
    WIN.append(w)
    pad_raw += voices([note(n) for n in notes], w)
    pad_raw += voices([note(root) * 2], w) * 0.8
    sub_raw += np.sin(2 * np.pi * note(root) * T) * w
lfo = 0.5 + 0.5 * np.sin(2 * np.pi * T / 9.0 - 1.0)
pad = lp(pad_raw, 500) * (1 - lfo) + lp(pad_raw, 1700) * lfo
lvl = np.minimum(T / 4.0, 1) * 1.0 + 0.2 * sstep((T - fr(660)) / 3) + 0.2 * sstep((T - fr(2250)) / 1.5)
drop = smooth(smooth(((T >= fr(1710)) & (T < fr(1740))).astype(float), 0.995), 0.995)
drop /= max(drop.max(), 1e-9)  # smoothed 0.5s gate, f1710-f1740
pad *= lvl * (1 - 0.5 * drop)
bed[0] += pad * 0.55 + 0.1 * np.roll(pad, int(0.017 * SR))
bed[1] += pad * 0.55 + 0.1 * np.roll(pad, int(0.011 * SR))

# sub drone follows the chord root; sub pulse on the 120 BPM grid; both drop out at f1710
gate = np.clip((T - fr(660)) / 2, 0, 1) * (1 - np.clip(drop * 1.2, 0, 1)) * (1 - sstep((T - fr(2200)) / 1.0))
sub = lp(sub_raw, 120) * 0.22 * gate
bed[0] += sub; bed[1] += sub


def root_at(f):
    for s, e, _, _, r in PROG:
        if s <= f < e: return r
    return "D2"


k = 0
while fr(660) + k * 0.5 < fr(2200):
    tt = fr(660) + k * 0.5; f = tt * FPS
    if not (fr(1710) - 0.02 <= tt < fr(1740)):
        r = note(root_at(f)) * 2 if note(root_at(f)) < 50 else note(root_at(f))
        add(bed, thump(r, 0.4, 0.1), tt, 0, 0.2 * (1.0 if k % 4 == 0 else 0.7))
    k += 1

# muted arpeggio, eighth notes (15 frames), tucked under the pad
for (a0, a1) in [(660, 1710), (1980, 2250)]:
    step = 0; tt = fr(a0)
    while tt < fr(a1) - 1e-6:
        f = tt * FPS
        ch = next(c for c in PROG if c[0] <= f < c[1])
        tones = [note(n) * 2 for n in ch[3][:4]]
        fq = tones[[0, 2, 1, 3, 2, 1, 3, 2][step % 8]]
        t = np.arange(int(0.5 * SR)) / SR
        x = (np.sin(2 * np.pi * fq * t) + 0.3 * tri(2 * np.pi * fq * t)) * env(len(t), 0.006, 0.16)
        add(bed, lp(x, 1500), tt, [-0.35, 0.35][step % 2], 0.085 * (1.0 if step % 2 == 0 else 0.7))
        step += 1; tt += 0.25

# ---------- SFX (velvet bells, thocks, whoosh, kick ticks) ----------
t = C("collision_shimmer")
for i, n in enumerate(["D5", "A5", "E6", "A6"]):
    add(sfx, velvet(note(n), 3.0, 1.1), t + i * 0.015, (i - 1.5) / 3, 0.2)
add(sfx, lp(noise_sweep(2.2, 800, 3000, a=0.05, tau=0.7), 3000), t, 0, 0.2)
add(sfx, thump(70, 0.8, 0.25), t, 0, 0.3)
for i, n in enumerate(["D5", "A5", "D6"]):
    add(sfx, velvet(note(n), 2.0, 0.7), 0.8 + i * 0.9, -0.5 + 0.5 * i, 0.07)

# ~14 soft woody thocks over f500-620, jittered in time and level
cu = cues["key_taps"]; t0, t1 = fr(cu["frame"]), fr(cu["end_frame"])
NT = 14
for i in range(NT):
    tt = t0 + (t1 - t0 - 0.12) * (i + rng.uniform(-0.3, 0.3)) / (NT - 1)
    tt = min(max(tt, t0), t1 - 0.1)
    add(sfx, thock(rng.uniform(140, 210)), tt, rng.uniform(-.2, .2), rng.uniform(0.05, 0.1))

t = C("enter_whoosh")
add(sfx, lp(click(1400, 0.02), 3000), t, 0, 0.3)
add(sfx, thump(110, 0.2, 0.05), t, 0, 0.25)
for pan, (f0, f1) in [(-0.7, (300, 6000)), (0.7, (400, 7000))]:
    add(sfx, noise_sweep(1.6, f0, f1, a=0.4, tau=0.5), t + 0.02, pan, 0.22)

t = C("comet_bell_sweep")
for i, (n, p) in enumerate([("D5", -0.8), ("A5", 0.0), ("E6", 0.8)]):
    add(sfx, velvet(note(n), 2.6, 0.9), t + i * 0.16, p, 0.22)

for n, f, p in [("synapse_ping_1", "A5", -0.85), ("synapse_ping_2", "D6", 0.0), ("synapse_ping_3", "F6", 0.85)]:
    add(sfx, velvet(note(f), 1.8, 0.5), C(n), p, 0.2)

cu = cues["morph_swell"]
t0 = fr(cu["frame"]); dur = fr(cu["end_frame"]) - t0 + 0.6
x = rng.standard_normal(int(dur * SR)); out = np.zeros_like(x); blocks = 40
edges = np.linspace(0, len(x), blocks + 1, dtype=int)
for k in range(blocks):
    b, a = signal.butter(2, 7000 * (250 / 7000) ** (k / (blocks - 1)) / (SR / 2))
    out[edges[k]:edges[k + 1]] = signal.lfilter(b, a, x[edges[k]:edges[k + 1]])
add(sfx, out / np.max(np.abs(out)) * np.sin(np.pi * np.linspace(0, 1, len(x)) ** 0.7) ** 1.5, t0, 0, 0.3)

t = C("tab_open_chord")
add(sfx, lp(click(1800, 0.01), 3000), t, 0, 0.25)
for i, n in enumerate(["D3", "A3", "E4", "A4"]):
    add(sfx, velvet(note(n), 3.2, 1.4), t + 0.02 + i * 0.03, (i - 1.5) / 4, 0.2)

t = C("amber_chime")
add(sfx, velvet(note("F5"), 2.6, 1.0), t, -0.2, 0.2)
add(sfx, velvet(note("A5"), 2.6, 1.0), t + 0.09, 0.2, 0.17)

add(sfx, lp(click(2200, 0.012), 3000), C("confirm_click_1"), 0, 0.3)
add(sfx, lp(click(2800, 0.012), 3000), C("confirm_click_2"), 0, 0.35)
add(sfx, velvet(note("D6"), 2.2, 0.8), C("confirm_bell"), 0, 0.2)
add(sfx, velvet(note("A5"), 2.2, 0.8), C("confirm_bell") + 0.08, 0.2, 0.15)

# montage: tight muted sub-kick plus soft high-passed air swell
for n in ["tick_1", "tick_2", "tick_3"]:
    t = C(n)
    add(sfx, lp(thump(52, 0.22, 0.05), 160) * 1.3, t, 0, 0.6)
    nz = hp(rng.standard_normal(int(0.9 * SR)), 4000)
    sw = nz * np.sin(np.pi * np.clip(np.arange(len(nz)) / SR / 0.9, 0, 1) ** 0.6) ** 2
    add(sfx, sw / (np.max(np.abs(sw)) + 1e-9), t, 0, 0.12)

t = C("finale_bloom")
for i, n in enumerate(["D3", "A3", "D4", "A4", "E5"]):
    add(sfx, velvet(note(n), 5.0, 2.4), t + i * 0.02, (i - 2) / 4, 0.25)

# ---------- master: both buses through one stereo hall reverb ----------
n_ir = int(2.6 * SR); tt = np.arange(n_ir) / SR
ir = np.stack([rng.standard_normal(n_ir), rng.standard_normal(n_ir)])
ir *= np.exp(-tt / 0.55) * np.minimum(tt / 0.012, 1)
ir = np.stack([hp(lp(ir[c], 5000), 160) for c in range(2)])  # no sub energy in the hall: avoids random LF modes

def flatten(x, env_):
    """Whiten the noise IR so sustained pad tones are not boosted or cut at random."""
    for _ in range(3):
        X = np.fft.rfft(x)
        m = np.abs(X)
        sm = np.sqrt(np.convolve(m ** 2, np.ones(401) / 401, "same")) + 1e-9
        x = np.fft.irfft(X / m * sm, len(x)) * env_
        x = x / (np.max(np.abs(x)) + 1e-9)
    return x


_env = np.exp(-tt / 0.55) * np.minimum(tt / 0.012, 1)
ir = np.stack([flatten(ir[c], _env) for c in range(2)])
ir = ir / np.sqrt(np.sum(ir ** 2, axis=1, keepdims=True)) * 0.5
mix = bed + sfx * 10 ** (SFX_DB / 20)
wet = np.stack([signal.fftconvolve(mix[c], ir[c])[:N] for c in range(2)])
out = mix * 0.75 + wet * 0.3
out = np.stack([lp(out[c], 9500) for c in range(2)])
sos = signal.butter(2, 28 / (SR / 2), "high", output="sos")
out = np.stack([signal.sosfilt(sos, out[c]) for c in range(2)])
out = np.tanh(out / (np.max(np.abs(out)) + 1e-9) * 1.6) / np.tanh(1.6) * 0.9  # soft limiter
fo = np.clip((fr(2520) - T) / (fr(2520) - fr(2475)), 0, 1)
out *= sstep(fo) * np.minimum(T / 0.5, 1)

tmp = tempfile.mkdtemp()
raw = os.path.join(tmp, "raw.wav")
pcm = (np.clip(out, -1, 1).T * 32767).astype(np.int16)
with wave.open(raw, "wb") as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(SR); w.writeframes(pcm.tobytes())

# ---------- loudnorm two-pass ----------
I, TP, LRA = -14.0, -1.0, 7.0
p1 = subprocess.run(["ffmpeg", "-hide_banner", "-i", raw, "-af",
    f"loudnorm=I={I}:TP={TP}:LRA={LRA}:print_format=json", "-f", "null", "-"],
    capture_output=True, text=True).stderr
j = json.loads(p1[p1.rindex("{"):p1.rindex("}") + 1])
af = (f"loudnorm=I={I}:TP={TP}:LRA={LRA}:measured_I={j['input_i']}:measured_TP={j['input_tp']}:"
      f"measured_LRA={j['input_lra']}:measured_thresh={j['input_thresh']}:offset={j['target_offset']}:linear=true,"
      f"aresample=48000,apad=whole_dur={DUR},atrim=0:{DUR}")
dst = os.path.join(sys.argv[1] if len(sys.argv) > 1 else HERE, "soundtrack.wav")
subprocess.run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", raw, "-af", af,
                "-ar", "48000", "-ac", "2", "-c:a", "pcm_s16le", dst], check=True)
print("wrote", dst)
