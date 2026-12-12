# Big Brain promo reel: build spec

42.000 s, 1920x1080, 60 fps, 2520 frames. Tempo 120 BPM: 1 beat = 30 frames = 0.5 s. All frame numbers are absolute.

## 1. Palette

| Token | Hex | Use |
|---|---|---|
| void | `#06050A` | Background (deeper than the TUI's `#0B0A10`, so the slab floats) |
| opus | `#E07A5F` | Opus / Claude, warm bloom |
| opusHi | `#F6A68D` | Opus highlight |
| neon | `#6CB4EE` | Neon / Gemini, cool bloom |
| neonHi | `#A8D8FF` | Neon highlight |
| iris | `#B4A0E5` | Bridge between both halves |
| amber | `#F4C86E` | Warnings, Confirm state |
| snow | `#F5F4FA` | Type, sparks, flashes |

## 2. Global look

### Background
- Base fill `void`.
- Two radial blooms, breathing slowly (sine, 8 s period, opposite phase): warm (opus, 18% alpha, radius 900 px) centred at (20%, 55%); cool (neon, 16% alpha, radius 900 px) centred at (80%, 45%).
- Starfield: 80 particles, size 1 to 2.5 px, alpha 0.2 to 0.8, three depth layers. Each drifts at 0.15x the camera rotation (parallax), plus a constant 2 px/s idle drift.

### Glass terminal slab
| Property | Value |
|---|---|
| Corner radius | 20 px |
| Rim | 1 px gradient border, terracotta to iris to ice-blue (`#E07A5F` to `#B4A0E5` to `#6CB4EE`), 135 deg |
| Shadow | `0 60px 120px rgba(0,0,0,0.65)` plus `0 20px 40px rgba(0,0,0,0.5)` |
| Underglow | radial gradient under the slab, iris at 12% alpha, 140% width, 40% height |
| Sheen | `linear-gradient(25deg, transparent 30%, rgba(255,255,255,0.06) 50%, transparent 70%)`; background-position shifts by `rotateY * 4 px/deg` |
| Chrome | Frameless: no traffic lights, no title bar |
| Source frames | 3200 px wide or more (1.65x macro zooms must stay sharp) |

### Kinetic type
| Property | Value |
|---|---|
| Family | SF Pro Display, fallback Inter |
| Weight | Bold (titles), Semibold (captions) |
| Tracking | `-0.035em` |
| Sizes | Titles 84 to 108 px; shot captions 64 to 76 px |
| Colour | snow; keywords may take opusHi / neonHi / iris |
| Reveal | 16 frames: opacity 0 to 1, translateY 22 to 0 px, blur 10 to 0 px, ease `expoSoft` |
| Exit | Reverse, 10 frames (opacity 1 to 0, translateY 0 to -12 px, blur 0 to 10 px) |
| Legibility | Never over busy TUI text. Use clean margins, or a scrim (`linear-gradient` void 0.78 to 0, 280 px tall) |

## 3. Easing library (code-ready)

```ts
// cubic-bezier(x1,y1,x2,y2) evaluated by Newton iteration; t in [0,1]
export const EASE = {
  expoSoft: [0.16, 1, 0.3, 1],        // reveals (type), default
  expoOut:  [0.19, 1, 0.22, 1],       // swoops / dollies
  quintOut: [0.22, 1, 0.36, 1],       // camera crane, slab entrance
  quintInOut: [0.83, 0, 0.17, 1],     // pull-backs, morph
  sineInOut: [0.37, 0, 0.63, 1],      // idle breathing
  linear: [0, 0, 1, 1],
} as const;
// closed forms
export const expoOut = (t:number)=> t>=1?1:1-Math.pow(2,-10*t);
export const quintOut = (t:number)=> 1-Math.pow(1-t,5);
export const quintInOut = (t:number)=> t<.5?16*t**5:1-Math.pow(-2*t+2,5)/2;
// Particle spring (damped, per-axis): x'' = -k(x-target) - c x'
export const SPRING = { stiffness: 120, damping: 14, mass: 1 };      // assemble
export const SPRING_SOFT = { stiffness: 60, damping: 12, mass: 1 };  // drift/settle
// Remotion: spring({frame, fps:60, config:{stiffness:120,damping:14,mass:1}})
```

## 4. Shots

| # | Frames | Seconds | Title / caption | Content |
|---|---|---|---|---|
| 1 | 0-210 | 0.00-3.50 | "Two minds." | Terracotta and ice-blue sparks spiral inward over the starfield; collide in a flash at f210 |
| 2 | 210-480 | 3.50-8.00 | "One brain." | ~450 braille dots burst and spring-assemble into the 44x20 cortex; 3D orbit; resolves into the glass slab f390-480 |
| 3 | 480-660 | 8.00-11.00 | "Ask once." | Dive to chat box; prompt types f500-620; Enter f660 fires hairline sweep; ghost wordmark dissolves |
| 4A | 660-870 | 11.00-14.50 | "Claude & Gemini. Equal halves." | Macro dolly across the midline; comet spark Opus to Neon at f750 |
| 4B | 870-1140 | 14.50-19.00 | "They think. Limbs do." | Crane down the brainstem along growing axons; bulbs bloom at f960 (haiku), f1020 (sonnet-5.5), f1080 (flash-lite) |
| 5 | 1140-1440 | 19.00-24.00 | "One answer." | Pull back; 13-step morph to compact header f1140-1230; answer streams beside gradient rail; scrollbar flick f1340-1420 |
| 6 | 1440-1710 | 24.00-28.50 | "See where they disagree." | Macro punch-in; chip "⚡ 1 disagreement" expands at f1470 into side-by-side Opus and Neon cards |
| 7 | 1710-1980 | 28.50-33.00 | "You stay in control." | Glide to approval bar "⚠ RISKY · git push origin main"; first press f1830 turns Confirm amber; second press f1890 |
| 8a | 1980-2070 | 33.00-34.50 | "60 fps. Rust." | `?` help scrim over a scroll |
| 8b | 2070-2160 | 34.50-36.00 | "Any terminal." | Split wipe: TrueColor vs `--ascii`/`--static` fallback |
| 8c | 2160-2250 | 36.00-37.50 | "Zero credentials touched." | Peek scrim over unmodified claude/agy panes |
| 9 | 2250-2520 | 37.50-42.00 | "Two minds. One brain." | Finale lockup (see 4.9) |

### 4.1 Shot 1, "Two minds." (f0-210)
- Title at f20, size 108, centred above the spiral centre (y 18%), exits f180 (10 frames).
- Sparks: 14 px core snow, 60 px glow in opus / neon. Logarithmic spiral toward the screen centre; radius `r(t)=620*(1-expoIn(t))`, angle `theta = 2.2 turns`, opposite phase by pi. Each leaves a 40-sample fading trail.
- f210: collision flash (snow, 100% to 0 over 24 frames, radial scale 0.2 to 2.4), a 1-frame white-blend peak at 0.35 alpha.

### 4.2 Shot 2, "One brain." (f210-480)
- ~450 braille dots (`⠁..⣿` glyph or 3 px dots) burst from the flash point at v0 random 900 to 1800 px/s, then spring (`SPRING`) to their cortex cells (44 columns x 20 rows grid) between f240 and f330, staggered by cell distance (0 to 30 frames). Colour: left half opus, right half neon, centre column iris.
- Title at f230, size 96, bottom-left clean margin, exits f370.
- Slab fades in f390 to f480: scale 0.94 to 1.0 on `quintOut`, opacity 0 to 1, shadow and underglow ramp.

### 4.3 Shot 3, "Ask once." (f480-660)
- Caption at f490, size 72, top margin over scrim. Prompt types f500-620, one char every ~2.6 frames: "Review our auth middleware for race conditions" (46 chars), caret blinking every 30 frames.
- f660: Enter; hairline (1 px, 1920 wide, snow gradient) sweeps full width in 18 frames (`expoOut`), ghost wordmark (opacity 0.08) dissolves over 24 frames.

### 4.4 Shots 4A and 4B (hero)
- 4A: macro dolly, translateX -160 to +160 px over 210 frames, scale 1.65 held, sheen sweeping. Comet spark ✦ flies Opus to Neon at f750 (24 frames, `expoOut`, with a 30-sample trail in opusHi to neonHi gradient). Caption "Claude & Gemini. Equal halves." fades in at f690, exits f850. Iris glow pulse at the midline at impact.
- 4B: crane down the brainstem (translateY -420 px over 270 frames). Axons grow along paths (stroke-dashoffset), pulses ride at 1 beat per segment. Bulbs ◉ bloom with a 20-frame scale 0 to 1.15 to 1 spring: haiku f960, sonnet-5.5 f1020, flash-lite f1080. Caption "They think. Limbs do." at f900, exits f1120, placed in the left margin.

### 4.5 Shot 5 (f1140-1440)
- f1140-1230: pull back and run the true 13-step cortex-to-compact-header morph, one step per ~7 frames; step easing `quintInOut` overall.
- f1230-1440: answer streams beside the gradient rail at ~38 chars/s. Scrollbar flick f1340-1420 (thumb travels 0 to 62%, `expoOut`).
- Caption "One answer." f1150, exits f1330.

### 4.6 Shot 6 (f1440-1710)
- Macro punch-in to chip. f1470: chip expands (width and height spring) to two side-by-side cards, Opus (terracotta rim) left and Neon (ice-blue rim) right; Tab key hint pulses.
- Caption "See where they disagree." f1450, exits f1690.

### 4.7 Shot 7 (f1710-1980)
- Glide to approval bar. Caption "You stay in control." f1725.
- f1830: first press, Confirm button turns amber (colour tween 8 frames). f1890: second press; Confirm flashes snow then resolves to iris check at f1900.

### 4.8 Shot 8, montage (3 x 90 frames)
Hard-cut stingers on beats f1980 / f2070 / f2160; captions reveal 4 frames after each cut, exit 10 frames before the next.

### 4.9 Shot 9, finale (f2250-2520)
- f2250-2330: camera pulls back to the void (scale 1.2 to 0.62, `quintInOut`).
- Layout (centre, top to bottom): glowing hero cortex (scale 0.62, bloom 40 px); wordmark "Big Brain" 108 px Bold, iris-bridged (opus to iris to neon gradient fill, iris glow); feathered hairline 720 x 1 px; "Two minds. One brain." 64 px Semibold; "Claude Opus × Gemini Neon · Rust + Ratatui" 28 px, snow 60%.
- Stagger reveals 16 frames each at f2270, f2290, f2310, f2330, f2350.
- Fade to black f2475-2520 (linear on opacity, ease `sineInOut`); audio fades concurrently.

## 5. Camera keyframes

Camera is a 3D transform on the slab group: `perspective: 1800px`, transform order `translate3d(x,y,z) rotateX rotateY scale`. Frames are absolute; interpolation goes from the row's keyframe to the next, using that row's ease.

| Frame | rotateX | rotateY | scale | translate x, y (px) | Ease to next |
|---|---|---|---|---|---|
| 0 | 0 | 0 | 1.0 | 0, 0 | sineInOut |
| 210 | 10 | -20 | 1.25 | 0, 0 | quintOut |
| 390 | 4 | -8 | 1.05 | 0, 0 | quintOut |
| 480 | 2 | 0 | 0.94 | 0, 0 | expoOut |
| 520 | 8 | -5 | 1.42 | 120, -300 | sineInOut (hold, 0.3 deg drift) |
| 660 | 8 | -5 | 1.42 | 120, -300 | expoOut |
| 690 | 4 | 0 | 1.65 | -160, 0 | linear (dolly) |
| 870 | 4 | 0 | 1.65 | 160, 0 | quintOut |
| 880 | 12 | 0 | 1.55 | 0, 80 | linear (crane) |
| 1140 | 12 | 3 | 1.55 | 0, -420 | quintInOut |
| 1230 | 3 | 0 | 0.96 | 0, 0 | sineInOut |
| 1440 | 3 | 0 | 1.0 | 0, 40 | expoOut |
| 1470 | 5 | 4 | 1.65 | -80, 120 | quintOut |
| 1700 | 5 | 4 | 1.65 | -80, 120 | expoOut |
| 1710 | 3 | 0 | 1.0 | 0, 0 | quintOut |
| 1790 | 6 | -3 | 1.5 | 0, 340 | sineInOut (hold) |
| 1980 | 6 | -3 | 1.5 | 0, 340 | cut |
| 1980 / 2070 / 2160 | 0 | 0 | 1.08 | 0, 0 | hard cuts; 1.08 to 1.0 push over 90 frames, linear |
| 2250 | 0 | 0 | 1.2 | 0, 0 | quintInOut |
| 2330 | 0 | 0 | 0.62 | 0, -60 | linear |
| 2520 | 0 | 0 | 0.60 | 0, -60 | n/a |

Idle: add 0.25 deg sine wobble on rotateY (period 6 s) except in the montage and finale. Starfield offset = `0.15 * (rotateY*dx + rotateX*dy)` where dx,dy = 14 px per degree.

## 6. Audio

Everything lives in `video/spec/audio/`: `cues.json` (frame-locked cue list), `gen_audio.py` (numpy/scipy synth + two-pass loudnorm), `soundtrack.wav` (48 kHz stereo, 42.000 s, -14 LUFS, -1.0 dBTP). Pads in D minor lifting to Dadd9 at f2250; sub pulse from f660 on the beat, 0.5 s dropout at f1710; micro-SFX at the frames above; resonant tail f2250-2520 fading to silence by f2520. Play with `<Audio src="spec/audio/soundtrack.wav" />` starting at frame 0, volume 1.

## 7. Implementation notes
- Use frame-driven animation only (no CSS transitions or real-time clocks), so renders are deterministic.
- All colours go through the palette tokens above; no pure black or pure white.
- Keep the TUI source frames as pre-rendered stills or video at 3200 px wide or more.
