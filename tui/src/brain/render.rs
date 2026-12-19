//! Stage background glow, dome-shaded Braille brain painter, traveling fold
//! pulse, midline corpus callosum spark, wordmark halo, and ASCII fallback.

use super::axons::{self, StageCanvas, TextOverlay, bz, trace_curve};
use super::geometry::{
    BrainMesh, COMPACT_H, COMPACT_W, HERO_H, HERO_W, Tissue, build_brain, compact_mesh, h2,
    hero_mesh, morph_dims, morph_mesh, sstep,
};
use super::{BrainMode, BrainState, SparkDir};
use crate::theme::{self, ColorTier};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::cell::RefCell;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq, Eq)]
struct GlowKey {
    w: u16,
    h: u16,
    q_morph: u8,
    c0: u16,
    r0: u16,
    bw: u16,
    bh: u16,
    stand_in: bool,
    q_la: u8,
    q_ra: u8,
    q_tension: u8,
}

#[inline]
fn effective_morph(state: &BrainState) -> f32 {
    state.morph.map_or(
        match state.mode {
            BrainMode::Hero => 1.0,
            BrainMode::Compact => 0.0,
        },
        |m| m.clamp(0.0, 1.0),
    )
}

thread_local! {
    static SCRATCH_CANVAS: RefCell<Option<StageCanvas>> = const { RefCell::new(None) };
    static GLOW_CACHE: RefCell<Option<(GlowKey, Vec<Color>)>> = const { RefCell::new(None) };
    static GLOW_SCRATCH: RefCell<Vec<[f32; 3]>> = const { RefCell::new(Vec::new()) };
    static SHRUNK_MESH_CACHE: RefCell<Option<(u16, u16, bool, BrainMesh)>> = const { RefCell::new(None) };
}

fn with_cached_shrunk_mesh<R>(w: u16, h: u16, compact: bool, f: impl FnOnce(&BrainMesh) -> R) -> R {
    SHRUNK_MESH_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let hit = cache
            .as_ref()
            .is_some_and(|(cw, ch, cc, _)| *cw == w && *ch == h && *cc == compact);
        if !hit {
            *cache = Some((w, h, compact, build_brain(w, h, compact)));
        }
        f(&cache.as_ref().expect("just populated").3)
    })
}

/// Dual-harmonic breathing `0..=1`: a slow fundamental with a softer second
/// harmonic, so the inhale and exhale are not a plain sine.
fn breath(t: f32, phase: f32) -> f32 {
    let a = (t * 1.05 + phase).sin();
    let b = (t * 2.1 + phase * 1.7 + 0.6).sin();
    (0.5 + 0.5 * (0.8 * a + 0.2 * b)).clamp(0.0, 1.0)
}

/// Deterministic per-dot hash.
#[inline]
fn dot_hash(x: u16, y: u16) -> u32 {
    let mut h = u32::from(x).wrapping_mul(374_761_393) ^ u32::from(y).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

fn bg_rgb() -> [f32; 3] {
    match theme::BG {
        Color::Rgb(r, g, b) => [f32::from(r), f32::from(g), f32::from(b)],
        _ => [11.0, 10.0, 16.0],
    }
}

fn right_palette(stand_in: bool) -> (Color, Color) {
    if stand_in {
        (
            theme::AMBER_SLATE,
            theme::lerp(theme::AMBER_SLATE, theme::WARNING, 0.45),
        )
    } else {
        (theme::GEMINI, theme::GEMINI_HI)
    }
}

fn cell_color(core: Color, hi: Color, e: f32, lam: f32, au: f32, wv: f32, z: f32) -> Color {
    let tint_d = theme::lerp(theme::PLUM2, core, 0.4);
    let mut col = theme::lerp(theme::PLUM, tint_d, (e * lam * 1.05).clamp(0.0, 1.0));
    col = theme::lerp(col, theme::FISS, (1.0 - sstep(0.0, 0.2, au)) * 0.65);
    if wv > 0.0 {
        col = theme::lerp(
            col,
            theme::lerp(theme::PLUM, hi, 0.5),
            (wv * 0.55 * z).clamp(0.0, 1.0),
        );
    }
    col
}

#[allow(clippy::too_many_arguments)]
fn paint_stage_glow(
    bg: &mut [[f32; 3]],
    area: Rect,
    morph_f: f32,
    c0: u16,
    r0: u16,
    bw: u16,
    bh: u16,
    right_core: Color,
    breath: f32,
    la: f32,
    ra: f32,
    tension: f32,
) {
    let w = f32::from(area.width);
    let h = f32::from(area.height);

    let cx = if bw > 0 {
        f32::from(c0) + f32::from(bw) * 0.5
    } else {
        w * 0.5
    };
    let cy = if bh > 0 {
        f32::from(r0) + f32::from(bh) * 0.5
    } else {
        h * 0.5
    };

    let max_ry = cy.min(h - 1.0 - cy).max(1.5);
    let hero_rx = (w * 0.34).max(16.0);
    let hero_ry = (h * 0.55).max(10.0);
    let rx = 14.0 + (hero_rx - 14.0) * morph_f;
    let ry = (4.5 + (hero_ry - 4.5) * morph_f).min(max_ry);
    let spread = 5.0 + (11.0 - 5.0) * morph_f;
    let outer_ry = (h * 0.65).max(6.0).min(max_ry);

    axons::blend_glow_f32(
        bg,
        area,
        cx,
        cy,
        (w * 0.48).max(12.0),
        outer_ry,
        theme::lerp(theme::CLAUDE, right_core, 0.5),
        0.012 + 0.008 * breath + 0.012 * ((la + ra) * 0.5),
    );
    axons::blend_glow_f32(
        bg,
        area,
        cx - spread,
        cy,
        rx,
        ry,
        theme::CLAUDE,
        (0.018 + 0.080 * la) * (0.92 + 0.08 * breath),
    );
    axons::blend_glow_f32(
        bg,
        area,
        cx + spread,
        cy,
        rx,
        ry,
        right_core,
        (0.018 + 0.080 * ra) * (0.92 + 0.08 * breath),
    );
    // Compact header: a wide, low warm-left / cool-right aura that fades to
    // zero vertically (no hard top/bottom edge) so the small cortex floats in it.
    let compact = (1.0 - morph_f).clamp(0.0, 1.0);
    if compact > 0.02 {
        let aura_rx = (w * 0.30).clamp(18.0, 36.0);
        let aura_ry = ry.max(2.0).min(max_ry);
        let k = compact * (0.92 + 0.08 * breath);
        axons::blend_glow_f32(
            bg,
            area,
            cx - spread - 6.0,
            cy,
            aura_rx,
            aura_ry,
            theme::CLAUDE,
            (0.030 + 0.050 * la) * k,
        );
        axons::blend_glow_f32(
            bg,
            area,
            cx + spread + 6.0,
            cy,
            aura_rx,
            aura_ry,
            right_core,
            (0.030 + 0.050 * ra) * k,
        );
    }
    if tension > 0.05 {
        let mid_rx = 2.8 + (4.5 - 2.8) * morph_f;
        let mid_ry = (f32::from(bh) * 0.45).max(2.0).min(max_ry);
        axons::blend_glow_f32(
            bg,
            area,
            cx,
            cy,
            mid_rx,
            mid_ry,
            theme::lerp(theme::WARNING, theme::IRIS, breath),
            0.09 * tension,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_mesh(
    canvas: &mut StageCanvas,
    mesh: &BrainMesh,
    c0: u16,
    r0: u16,
    state: &BrainState,
    right_core: Color,
    right_hi: Color,
    halo_center: Option<(f32, f32)>,
) {
    let la = state.left_activity.clamp(0.0, 1.0);
    let ra = state.right_activity.clamp(0.0, 1.0);
    let time = state.t;
    let breath_l = breath(time, 0.0);
    let breath_r = breath(time, -0.85);
    let e_l = (0.28 + 0.72 * la) * (0.86 + 0.22 * breath_l);
    let e_r = (0.28 + 0.72 * ra) * (0.86 + 0.22 * breath_r);
    let tension = state.tension.clamp(0.0, 1.0);
    let wake_active = state.wake_pulse > 0.001 && state.wake_pulse < 0.999;
    let wake_front = 1.15 - state.wake_pulse * 1.30;
    let wake_fade = 1.0 - state.wake_pulse * 0.45;

    let amp_l = sstep(0.12, 0.35, la) * la;
    let sharp_l = (2.6 - 0.9 * la).clamp(1.2, 3.0);
    let amp_r = sstep(0.12, 0.35, ra) * ra;
    let sharp_r = (2.6 - 0.9 * ra).clamp(1.2, 3.0);

    // Wave along the gyri: body, plus a short fading wake behind the crest.
    let wave_for = |amp: f32, sharp: f32, au: f32| -> f32 {
        if amp <= 0.0 {
            return 0.0;
        }
        let ph = au * 7.0 - time * 2.6;
        let phase = ph.sin();
        if phase > 0.0 {
            return amp * phase.powf(sharp);
        }
        // Wake: the pulse just passed (phase wrapped into -1.6..0 behind the crest).
        let w = ph.rem_euclid(std::f32::consts::TAU) - std::f32::consts::TAU;
        if w > -1.6 {
            let k = 1.0 + w / 1.6;
            amp * 0.30 * k * k
        } else {
            0.0
        }
    };
    // Specular crest: a narrow bright ridge at the wave peak.
    let crest_for = |amp: f32, au: f32| -> f32 {
        if amp <= 0.0 {
            return 0.0;
        }
        let phase = (au * 7.0 - time * 2.6).sin();
        amp * sstep(0.86, 1.0, phase)
    };

    let halo_dim = |ax: f32, ay: f32| -> f32 {
        if let Some((hcx, hcy)) = halo_center {
            let hx = hcx * 2.0;
            let hy = hcy * 4.0;
            let rho = ((ax - hx) / 40.0).hypot((ay - hy) / 10.0);
            0.25 + 0.75 * sstep(0.45, 1.0, rho)
        } else {
            1.0
        }
    };

    let w_usize = usize::from(mesh.w);
    let stage_w = usize::from(canvas.area.width);
    let stage_h = usize::from(canvas.area.height);
    let fissure_au = if mesh.w <= COMPACT_W { 0.25 } else { 0.18 };

    // A. Soft dome-shaded cell fill + no_p mask (pre-indexed filled cells)
    for &k in &mesh.filled_cells {
        let t = Tissue::from_u8(mesh.c_typ[k]);
        let r = k / w_usize;
        let c = k % w_usize;
        let cc = usize::from(c0) + c;
        let rr = usize::from(r0) + r;
        if cc < stage_w && rr < stage_h {
            canvas.no_p[rr * stage_w + cc] = true;
        }

        if canvas.tier != ColorTier::TrueColor {
            continue;
        }

        let cov = mesh.c_cov[k];
        let dn = mesh.c_dn[k].clamp(0.0, 1.0);
        let au = mesh.c_au[k];
        let v = mesh.c_v[k];
        let xs = mesh.c_xs[k];
        let zz = (1.0 - (1.0 - dn) * (1.0 - dn)).max(0.0).sqrt();
        let mut lam = (0.3 + 0.7 * zz - 0.4 * (v - 0.35)).clamp(0.0, 1.0);
        if t == Tissue::Cerebellum {
            lam *= 0.8;
        }
        let mut col = if t == Tissue::Brainstem {
            let wv_l = wave_for(amp_l, sharp_l, au);
            let wv_r = wave_for(amp_r, sharp_r, au);
            let a = cell_color(theme::CLAUDE, theme::CLAUDE_HI, e_l, lam, 1.0, wv_l, zz);
            let b = cell_color(right_core, right_hi, e_r, lam, 1.0, wv_r, zz);
            let seam = theme::lerp(a, b, sstep(-0.2, 0.2, xs));
            // Soft dark seam continues the fissure down the stem.
            theme::lerp(seam, theme::FISS, 0.22 * (1.0 - sstep(0.0, 0.16, au)))
        } else if xs < 0.0 {
            let wv_l = wave_for(amp_l, sharp_l, au);
            let c = cell_color(theme::CLAUDE, theme::CLAUDE_HI, e_l, lam, au, wv_l, zz);
            theme::lerp(c, theme::CLAUDE_HI, crest_for(amp_l, au) * 0.28 * zz)
        } else {
            let wv_r = wave_for(amp_r, sharp_r, au);
            let c = cell_color(right_core, right_hi, e_r, lam, au, wv_r, zz);
            theme::lerp(c, right_hi, crest_for(amp_r, au) * 0.28 * zz)
        };

        // Tension: opposing warm|cool shimmer along the midline fissure
        if tension > 0.01 && au < fissure_au {
            let shim = 0.5 + 0.5 * (time * 6.0 + v * 14.0).sin();
            let phase = if xs < 0.0 { shim } else { 1.0 - shim };
            let clash = theme::lerp(theme::CLAUDE_HI, right_hi, phase);
            let f = tension * (1.0 - sstep(0.0, fissure_au, au)) * 0.48;
            col = theme::lerp(col, clash, f);
        }

        if wake_active {
            let ring = (1.0 - sstep(0.0, 0.22, (v - wake_front).abs())) * wake_fade;
            if ring > 0.001 {
                let side_hi = if t == Tissue::Brainstem {
                    theme::lerp(theme::CLAUDE_HI, right_hi, sstep(-0.12, 0.12, xs))
                } else if xs < 0.0 {
                    theme::CLAUDE_HI
                } else {
                    right_hi
                };
                let wake_tint = theme::lerp(side_hi, theme::IRIS, 0.35);
                col = theme::lerp(col, wake_tint, ring * 0.65);
            }
        }

        // Small morphs (compact header) have only 1-2 dots on edge cells: soften
        // their coverage so they fade into the aura instead of reading as boxes.
        let small = 1.0 - sstep(26.0, 38.0, f32::from(mesh.w));
        let soft = cov.powf(1.45) * sstep(0.18, 0.80, cov);
        let cov_a = cov.sqrt() + (soft - cov.sqrt()) * small;
        let dome = 0.35 + 0.65 * sstep(0.0, 0.22, dn);
        let dome = dome + (0.18 + 0.82 * sstep(0.0, 0.40, dn) - dome) * small;
        let mut a = cov_a * dome;
        if halo_center.is_some() {
            a *= 0.45 + 0.55 * halo_dim((cc as f32 + 0.5) * 2.0, (rr as f32 + 0.5) * 4.0);
        }
        // Blend over the stage glow already in the canvas (never overwrite it
        // from the raw background), so the brain sits inside its halo.
        canvas.blend_bg(cc as isize, rr as isize, col, a);
    }

    // B. Crisp Braille outlines, fold lines, folia and tracts (pre-indexed active dots)
    let c_left_base = theme::lerp(theme::CLAUDE, theme::CLAUDE_HI, 0.25);
    let c_right_base = theme::lerp(right_core, right_hi, 0.25);
    let white = Color::Rgb(255, 255, 255);

    for dot in &mesh.dots {
        let au = dot.au;
        let xs = if dot.dx < 0.0 { -au } else { au };
        let (e, wv, blend, crest, act) = if dot.tissue == Tissue::Brainstem {
            let b = sstep(-0.2, 0.2, xs);
            let wv_l = wave_for(amp_l, sharp_l, au);
            let wv_r = wave_for(amp_r, sharp_r, au);
            let cr = crest_for(amp_l, au) * (1.0 - b) + crest_for(amp_r, au) * b;
            (
                e_l + (e_r - e_l) * b,
                wv_l + (wv_r - wv_l) * b,
                b,
                cr,
                la + (ra - la) * b,
            )
        } else if dot.dx < 0.0 {
            (
                e_l,
                wave_for(amp_l, sharp_l, au),
                0.0,
                crest_for(amp_l, au),
                la,
            )
        } else {
            (
                e_r,
                wave_for(amp_r, sharp_r, au),
                1.0,
                crest_for(amp_r, au),
                ra,
            )
        };

        let base = theme::lerp(c_left_base, c_right_base, blend);
        let mut a = if dot.is_outline {
            0.62 + 0.3 * e
        } else {
            0.42 + 0.4 * e
        };
        if dot.tissue == Tissue::Cerebellum {
            a *= 0.88;
        }

        let mut col = base;
        if wv > 0.0 {
            let hi_mix = theme::lerp(theme::CLAUDE_HI, right_hi, blend);
            col = theme::lerp(
                col,
                theme::lerp(hi_mix, white, 0.3),
                (wv * 0.9).clamp(0.0, 1.0),
            );
            a = (a + wv * 0.45).min(1.0);
        }
        if crest > 0.0 {
            col = theme::lerp(col, white, crest * 0.7);
            a = (a + crest * 0.35).min(1.0);
        }

        if tension > 0.01 && au < fissure_au {
            let shim = 0.5 + 0.5 * (time * 6.5 + dot.v * 16.0).sin();
            let phase = if dot.dx < 0.0 { shim } else { 1.0 - shim };
            let mut clash = theme::lerp(theme::CLAUDE_HI, right_hi, phase);
            let falloff = 1.0 - sstep(0.0, fissure_au, au);
            if tension >= 0.55 {
                let crest = (0.35 + 0.65 * (phase - 0.5).abs() * 2.0) * falloff;
                let warn_mix = ((tension - 0.55) / 0.45).clamp(0.0, 1.0) * 0.45 * crest;
                clash = theme::lerp(clash, theme::WARNING, warn_mix);
            }
            col = theme::lerp(col, clash, tension * (0.45 + 0.30 * falloff));
            a = (a + tension * (0.15 + 0.15 * falloff)).min(1.0);
        }

        if !dot.is_outline && dot.tissue == Tissue::Cerebrum {
            let h = dot_hash(dot.x, dot.y);
            // Delicate synaptic micro-sparks: a few folds flicker briefly, only
            // where the hemisphere is active. Deterministic in (dot, time).
            if h % 11 == 4 && act > 0.3 {
                let rate = 0.55 + 0.9 * ((h >> 5) & 15) as f32 / 15.0;
                let off = (h >> 9) as f32 * (1.0 / 8_388_608.0);
                let cyc = (time * rate + off).rem_euclid(1.0);
                if cyc < 0.075 {
                    let bell = (cyc / 0.075 * std::f32::consts::PI).sin();
                    let k = bell * sstep(0.3, 0.8, act);
                    col = theme::lerp(col, white, k * 0.65);
                    a = (a + k * 0.4).min(1.0);
                }
            }
            if h.is_multiple_of(18) {
                let phase_off = (h >> 8) as f32 * (1.0 / 16_777_216.0);
                let cyc = (time / 4.5 + phase_off).rem_euclid(1.0);
                if cyc < 0.14 {
                    let u = cyc / 0.14;
                    let bell = (u * std::f32::consts::PI).sin();
                    let hi_mix = theme::lerp(theme::CLAUDE_HI, right_hi, blend);
                    let glint = theme::lerp(hi_mix, white, 0.35);
                    col = theme::lerp(col, glint, bell * 0.55);
                    a = (a + bell * 0.25).min(1.0);
                }
            }
        }

        if wake_active {
            let ring = (1.0 - sstep(0.0, 0.22, (dot.v - wake_front).abs())) * wake_fade;
            if ring > 0.001 {
                let side_hi = theme::lerp(theme::CLAUDE_HI, right_hi, blend);
                let wake_tint = theme::lerp(side_hi, theme::IRIS, 0.35);
                col = theme::lerp(col, wake_tint, ring * 0.65);
                a = (a + ring * 0.35).min(1.0);
            }
        }

        let ax = f32::from(c0) * 2.0 + f32::from(dot.x);
        let ay = f32::from(r0) * 4.0 + f32::from(dot.y);
        a *= halo_dim(ax, ay);
        canvas.dot(ax, ay, theme::lerp(theme::BG, col, a.clamp(0.0, 1.0)));
    }
}

fn paint_particles(canvas: &mut StageCanvas, state: &BrainState, right_core: Color) {
    let w = f32::from(canvas.area.width);
    let h = f32::from(canvas.area.height);
    if w < 10.0 || h < 2.0 {
        return;
    }
    let count = (12.0 + 36.0 * effective_morph(state)).round() as usize;
    let seed = 4.0_f32;
    let time = state.t;
    let stage_w = usize::from(canvas.area.width);
    let stage_h = usize::from(canvas.area.height);

    for i in 0..count {
        let fi = i as f32;
        let bx = h2(fi, seed, 1.0) * w;
        let sp = 0.15 + h2(fi, seed, 2.0) * 0.35;
        let y = (h2(fi, seed, 3.0) * h - time * sp).rem_euclid(h);
        // Gentle lateral sway, slower for the dimmer (deeper) stars.
        let depth = h2(fi, seed, 4.0);
        let x = bx
            + (time * (0.25 + 0.3 * depth) + fi).sin() * 1.4
            + (time * 0.11 + fi * 2.3).sin() * 0.6;
        let cc = x.floor() as isize;
        let rr = y.floor() as isize;
        if cc < 0 || rr < 0 || cc >= stage_w as isize || rr >= stage_h as isize {
            continue;
        }
        if stage_h >= 3 && (rr == 0 || rr == stage_h as isize - 1) {
            continue;
        }
        if canvas.no_p[(rr as usize) * stage_w + (cc as usize)] {
            continue;
        }
        let tw = 0.30
            + 0.70
                * (0.5
                    + 0.5
                        * (0.75 * (time * (0.9 + 0.8 * depth) + fi * 2.1).sin()
                            + 0.25 * (time * 2.3 + fi * 4.7).sin()));
        let col = if x < w * 0.5 {
            theme::CLAUDE
        } else {
            right_core
        };
        canvas.dot(x * 2.0, y * 4.0, theme::lerp(theme::BG, col, 0.32 * tw));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_spark(
    canvas: &mut StageCanvas,
    state: &BrainState,
    c0: u16,
    r0: u16,
    bw: u16,
    bh: u16,
    right_core: Color,
    right_hi: Color,
    overlays: &mut Vec<TextOverlay>,
) {
    let Some(sp) = &state.spark else {
        return;
    };
    let p = sp.progress.clamp(0.0, 1.0);
    let cx = f32::from(c0) + f32::from(bw).max(12.0) * 0.5;
    let cy = f32::from(r0) + f32::from(bh).max(4.0) * 0.35;
    let span = (f32::from(bw) * 0.27).clamp(4.0, 12.0);
    let lift = (f32::from(bh) * 0.18).clamp(1.2, 3.6);

    let (x_start, x_end, c_start, c_end) = match sp.dir {
        SparkDir::LeftToRight => (cx - span, cx + span, theme::CLAUDE_HI, right_hi),
        SparkDir::RightToLeft => (cx + span, cx - span, right_hi, theme::CLAUDE_HI),
    };
    let arc = [
        [x_start, cy],
        [x_start + (x_end - x_start) * 0.28, cy - lift],
        [x_start + (x_end - x_start) * 0.72, cy - lift],
        [x_end, cy],
    ];

    // Faint guide arc, then a luminous tapered comet trail behind the head.
    trace_curve(
        canvas,
        arc,
        |u| theme::lerp(c_start, c_end, u),
        0.22,
        0.22,
        None,
        1.0,
    );
    let white = Color::Rgb(255, 255, 255);
    let tail = 0.34_f32;
    let n = 26;
    for k in (0..=n).rev() {
        let d = k as f32 / n as f32; // 0 at the head, 1 at the tail end
        let u = p - d * tail;
        if u < 0.0 {
            continue;
        }
        let pt = bz(arc, u);
        let fall = (1.0 - d).powf(1.7);
        let col = theme::lerp(theme::lerp(c_start, c_end, u), white, fall * 0.6);
        let a = (0.18 + 0.82 * fall).min(1.0);
        canvas.dot(pt[0] * 2.0, pt[1] * 4.0, theme::lerp(theme::BG, col, a));
        // Soft bloom along the brightest part of the tail.
        if d < 0.5 && k % 3 == 0 {
            canvas.glow(pt[0], pt[1], 2.4, 1.3, col, 0.10 * (1.0 - d * 2.0));
        }
    }

    let head = bz(arc, p);
    let head_col = theme::lerp(theme::CLAUDE, right_core, p);
    canvas.glow(head[0], head[1], 4.2, 2.0, head_col, 0.24);
    canvas.glow(cx, cy - lift * 0.5, 4.0, 2.0, theme::IRIS, 0.14);
    // Subtle bloom on the fissure cells the comet is passing.
    let near = 1.0 - ((head[0] - cx).abs() / 4.5).clamp(0.0, 1.0);
    if near > 0.0 {
        canvas.glow(
            cx,
            head[1],
            1.8,
            3.2,
            theme::lerp(theme::IRIS, white, 0.25),
            0.26 * near * near,
        );
    }

    let hx = (head[0].round() as u16).min(canvas.area.width.saturating_sub(1));
    let hy = (head[1].floor() as u16).min(canvas.area.height.saturating_sub(1));
    overlays.push(TextOverlay {
        x: hx,
        y: hy,
        text: "✦".to_string(),
        color: theme::lerp(Color::Rgb(255, 244, 236), theme::IRIS, 0.2),
        bold: true,
        centred: false,
    });

    if let Some(gist) = &sp.gist {
        let tag = match sp.dir {
            SparkDir::LeftToRight => format!("Opus → Neon · {gist}"),
            SparkDir::RightToLeft => format!("Neon → Opus · {gist}"),
        };
        let gy = r0.saturating_sub(2);
        overlays.push(TextOverlay {
            x: canvas.area.width / 2,
            y: gy,
            text: tag,
            color: theme::WARNING,
            bold: false,
            centred: true,
        });
    }
}

fn flush_canvas(canvas: &StageCanvas, buf: &mut Buffer) {
    let area = canvas.area;
    let w = usize::from(area.width);
    let h = usize::from(area.height);
    for r in 0..h {
        let by = area.y + r as u16;
        for c in 0..w {
            let bx = area.x + c as u16;
            let i = r * w + c;
            let Some(cell) = buf.cell_mut((bx, by)) else {
                continue;
            };
            if canvas.tier == ColorTier::TrueColor {
                let target = canvas.bg[i];
                if cell.bg != target {
                    cell.set_bg(target);
                }
            }
            let bm = canvas.bm[i];
            if bm != 0
                && let Some(ch) = char::from_u32(0x2800 | u32::from(bm))
            {
                let (col, _) = canvas.dcol[i];
                cell.set_char(ch);
                cell.set_fg(theme::map(canvas.tier, col));
            }
        }
    }
}

fn put_overlay(buf: &mut Buffer, area: Rect, tier: ColorTier, ov: &TextOverlay) {
    if ov.y >= area.height || area.width == 0 {
        return;
    }
    let w = u16::try_from(ov.text.width()).unwrap_or(u16::MAX);
    let rel_x = if ov.centred {
        let half = w / 2;
        ov.x.saturating_sub(half)
            .min(area.width.saturating_sub(w.min(area.width)))
    } else {
        ov.x.min(area.width.saturating_sub(1))
    };
    let abs_x = area.x + rel_x;
    let abs_y = area.y + ov.y;
    let max_w = usize::from(area.right().saturating_sub(abs_x));
    if max_w == 0 {
        return;
    }
    let mut style = Style::new().fg(theme::map(tier, ov.color));
    if ov.bold {
        style = style.add_modifier(Modifier::BOLD);
    }
    buf.set_stringn(abs_x, abs_y, &ov.text, max_w, style);
}

fn uses_large_wordmark(state: &BrainState, area: Rect) -> bool {
    state.show_wordmark
        && !state.caps.ascii_only
        && effective_morph(state) > 0.35
        && area.width >= 44
        && area.height >= HERO_H + 3
}

fn draw_large_wordmark(buf: &mut Buffer, area: Rect, tier: ColorTier, rel_y: u16) {
    const ROWS: [&str; 3] = [
        "█▀▀▀▄ ▀  ▄▄▄   █▀▀▀▄          ▀     ",
        "█▀▀▀▄ █ ▀▄▄█   █▀▀▀▄ █▀▀ ▄▀▀█ █ █▀▀▄",
        "█▄▄▄▀ █ ▄▄▄▀   █▄▄▄▀ █   ▀▄▄█ █ █  █",
    ];
    const WIDTH: u16 = 36;
    if rel_y + 2 >= area.height || area.width < WIDTH {
        return;
    }
    let start_x = area.x + area.width.saturating_sub(WIDTH) / 2;
    let left_cols = [theme::CLAUDE_HI, theme::CLAUDE_WORD, theme::CLAUDE];
    let right_cols = [theme::GEMINI_HI, theme::GEMINI_WORD, theme::GEMINI];

    for (dy, row) in ROWS.iter().enumerate() {
        let y = area.y + rel_y + dy as u16;
        for (dx, ch) in row.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let x = start_x + dx as u16;
            if x >= area.right() {
                break;
            }
            if let Some(cell) = buf.cell_mut((x, y)) {
                // "Big" drifts towards iris at its inner edge and "Brain" at
                // its own, so the two words meet in the middle.
                let fg = if dx < 12 {
                    theme::map(
                        tier,
                        theme::lerp(left_cols[dy], theme::IRIS, 0.22 * (dx as f32 / 11.0)),
                    )
                } else {
                    theme::map(
                        tier,
                        theme::lerp(
                            right_cols[dy],
                            theme::IRIS,
                            0.22 * (1.0 - dx.saturating_sub(15) as f32 / 20.0).clamp(0.0, 1.0),
                        ),
                    )
                };
                cell.set_char(ch);
                cell.set_fg(fg);
            }
        }
    }
}

fn draw_wordmark(buf: &mut Buffer, area: Rect, tier: ColorTier, rel_y: u16) {
    if rel_y >= area.height || area.width < 9 {
        return;
    }
    let x = area.x + area.width.saturating_sub(9) / 2;
    let y = area.y + rel_y;
    let left_st = Style::new()
        .fg(theme::map(tier, theme::CLAUDE_WORD))
        .add_modifier(Modifier::BOLD);
    let right_st = Style::new()
        .fg(theme::map(tier, theme::GEMINI_WORD))
        .add_modifier(Modifier::BOLD);
    buf.set_stringn(x, y, "Big ", usize::from(area.right() - x), left_st);
    buf.set_stringn(
        x + 4,
        y,
        "Brain",
        usize::from(area.right().saturating_sub(x + 4)),
        right_st,
    );
}

fn render_ascii(state: &BrainState, area: Rect, buf: &mut Buffer) {
    let tier = state.caps.color;
    let (right_core, _) = right_palette(state.stand_in);
    let la = state.left_activity.clamp(0.0, 1.0);
    let ra = state.right_activity.clamp(0.0, 1.0);
    let col_l = theme::lerp(theme::CLAUDE_DEEP, theme::CLAUDE, 0.35 + 0.65 * la);
    let col_r = theme::lerp(theme::GEMINI_DEEP, right_core, 0.35 + 0.65 * ra);

    let has_gist = state.spark.as_ref().is_some_and(|s| s.gist.is_some());
    let shown = state.limbs.len().min(5);
    let badge = state.limbs.len() > 5;
    let above = if has_gist {
        2_u16
    } else if state.show_wordmark {
        1
    } else {
        0
    };
    let below = u16::try_from(shown + usize::from(badge)).unwrap_or(6);

    let morph_f = effective_morph(state);
    let pw = (18.0 + (36.0 - 18.0) * morph_f).round() as u16;
    let ph = (5.0 + (12.0 - 5.0) * morph_f).round() as u16;
    let bw = pw.min(area.width.saturating_sub(2));
    let bh = ph.min(area.height.saturating_sub(above + below));
    let lay = plan_layout(state, area);
    let r0 = if lay.brain.height > 0 {
        lay.brain.y - area.y
    } else {
        above.min(area.height.saturating_sub(1))
    };
    let c0 = area.width.saturating_sub(bw) / 2;

    if bw >= 8 && bh >= 4 {
        let mid = c0 + bw / 2;
        for r in 0..bh {
            let v = (f32::from(r) + 0.5) / f32::from(bh);
            let row_y = area.y + r0 + r;
            if row_y >= area.bottom() {
                break;
            }
            let half_w = if v < 0.72 {
                let s = ((v - 0.34) / 0.38).abs();
                ((1.0 - s * s).max(0.0).sqrt() * f32::from(bw / 2)).round() as u16
            } else if v < 0.86 {
                (f32::from(bw / 2) * 0.72).round() as u16
            } else {
                (f32::from(bw / 2) * 0.22).round().max(2.0) as u16
            };

            for c in mid.saturating_sub(half_w)..=(mid + half_w).min(area.width.saturating_sub(1)) {
                let bx = area.x + c;
                let Some(cell) = buf.cell_mut((bx, row_y)) else {
                    continue;
                };
                if c == mid {
                    if state.tension > 0.05 {
                        let tick = (state.t * 4.0).floor() as usize;
                        let pos = usize::from(r) + tick;
                        let fg = if pos.is_multiple_of(2) {
                            theme::WARNING
                        } else {
                            theme::IRIS
                        };
                        let spark_mod = if state.tension >= 0.55 { 3 } else { 4 };
                        let ch = if pos.is_multiple_of(spark_mod) {
                            '!'
                        } else {
                            '|'
                        };
                        cell.set_char(ch);
                        cell.set_fg(theme::map(tier, fg));
                    } else {
                        cell.set_char('|');
                        cell.set_fg(theme::map(tier, theme::FISS));
                    }
                } else {
                    let is_left = c < mid;
                    let ch = if (0.72..0.86).contains(&v) {
                        '='
                    } else if (c + r) % 4 == 0 {
                        '~'
                    } else if (c + r) % 3 == 0 {
                        ':'
                    } else if r == 0 || r + 1 == bh {
                        '-'
                    } else {
                        '.'
                    };
                    cell.set_char(ch);
                    cell.set_fg(theme::map(tier, if is_left { col_l } else { col_r }));
                }
            }
        }
    }

    if state.show_wordmark && !has_gist {
        draw_wordmark(buf, area, tier, r0.saturating_sub(1));
    }

    if let Some(sp) = &state.spark {
        if bh >= 4 && bw >= 8 {
            let p = sp.progress.clamp(0.0, 1.0);
            let p = if sp.dir == SparkDir::RightToLeft {
                1.0 - p
            } else {
                p
            };
            let sx = c0 + 1 + (p * f32::from(bw.saturating_sub(3))).round() as u16;
            let sy = r0 + bh / 3;
            if let Some(cell) = buf.cell_mut((
                area.x + sx.min(area.width - 1),
                area.y + sy.min(area.height - 1),
            )) {
                cell.set_char('*');
                cell.set_fg(theme::map(tier, theme::WARNING));
            }
        }
        if let Some(gist) = &sp.gist {
            let tag = match sp.dir {
                SparkDir::LeftToRight => format!("Opus -> Neon . {gist}"),
                SparkDir::RightToLeft => format!("Neon -> Opus . {gist}"),
            };
            put_overlay(
                buf,
                area,
                tier,
                &TextOverlay {
                    x: area.width / 2,
                    y: r0.saturating_sub(2),
                    text: tag,
                    color: theme::WARNING,
                    bold: false,
                    centred: true,
                },
            );
        }
    }

    let mut dummy_canvas = StageCanvas::new(area, ColorTier::NoColor);
    let stem_x = f32::from(area.width) * 0.5;
    let stem_y = f32::from(r0 + bh);
    let overlays = axons::render_axons(
        &mut dummy_canvas,
        &state.limbs,
        stem_x,
        stem_y,
        state.t,
        true,
    );
    for ov in &overlays {
        put_overlay(buf, area, tier, ov);
    }
}

/// Placement shared by the renderer and [`super::layout`]. Coordinates are
/// absolute (they include `area.x` / `area.y`).
pub(crate) fn plan_layout(state: &BrainState, area: Rect) -> super::BrainLayout {
    let has_gist = state.spark.as_ref().is_some_and(|s| s.gist.is_some());
    let crown: u16 = if has_gist {
        2
    } else if state.show_wordmark {
        if uses_large_wordmark(state, area) {
            3
        } else {
            1
        }
    } else {
        0
    };
    let morph_f = effective_morph(state);
    let hero = morph_f > 0.35;
    let compact = !hero;
    // (brain width, brain height, rows reserved below the brain for axons)
    let (bw, bh, below) = if state.caps.ascii_only {
        let pw = (18.0 + (36.0 - 18.0) * morph_f).round() as u16;
        let ph = (5.0 + (12.0 - 5.0) * morph_f).round() as u16;
        let shown = state.limbs.len().min(5);
        let below = u16::try_from(shown + usize::from(state.limbs.len() > 5)).unwrap_or(6);
        let bw = pw.min(area.width.saturating_sub(2));
        let bh = ph.min(area.height.saturating_sub(crown + below));
        let ok = bw >= 8 && bh >= 4;
        (if ok { bw } else { 0 }, if ok { bh } else { 0 }, below)
    } else {
        let limbs_reserve: u16 = if state.limbs.is_empty() { 0 } else { 3 };
        let (tw, th) = if let Some(m) = state.morph {
            morph_dims(m)
        } else if hero {
            (HERO_W, HERO_H)
        } else {
            (COMPACT_W, COMPACT_H)
        };
        let bw = tw.min(area.width.saturating_sub(2));
        let bh = th.min(area.height.saturating_sub(crown + limbs_reserve));
        let has_mesh = if bw == tw && bh == th {
            true
        } else if compact {
            bw >= 8 && bh >= 3
        } else {
            (bw >= 22 && bh >= 10) || (bw >= 10 && bh >= 4)
        };
        let below = if state.limbs.is_empty() {
            0
        } else {
            // Axon fan: at most 10 rows (8 of curve + tip + label).
            area.height.saturating_sub(crown + bh).min(10)
        };
        (
            if has_mesh { bw } else { 0 },
            if has_mesh { bh } else { 0 },
            below,
        )
    };

    let rel_y = if state.caps.ascii_only {
        if bh > 0 {
            let block = crown + bh + below;
            let pad = area.height.saturating_sub(block) / 2;
            (pad + crown).min(area.height.saturating_sub(bh))
        } else {
            crown.min(area.height.saturating_sub(1))
        }
    } else if bh > 0 {
        let compact_y = area.height.saturating_sub(bh) / 2;
        let block = crown + bh + below;
        let pad = area.height.saturating_sub(block) / 2;
        let hero_y = (pad + crown).min(area.height.saturating_sub(bh));
        if morph_f <= 0.0 {
            compact_y
        } else if morph_f >= 1.0 {
            hero_y
        } else {
            (f32::from(compact_y) + (f32::from(hero_y) - f32::from(compact_y)) * morph_f).round()
                as u16
        }
    } else {
        crown.min(area.height.saturating_sub(1))
    };
    let x = area.x + area.width.saturating_sub(bw) / 2;
    let y = area.y + rel_y;
    let brain = Rect::new(x, y, bw, bh);
    let top = y.saturating_sub(crown).max(area.y);
    let bottom = (y + bh + below).min(area.bottom());
    let wing_row = if bh > 0 {
        y + if hero { bh * 11 / 20 } else { bh / 2 }
    } else {
        area.y + area.height / 2
    };
    super::BrainLayout {
        brain,
        axons: Rect::new(area.x, y + bh, area.width, bottom.saturating_sub(y + bh)),
        wing_row,
        block: Rect::new(area.x, top, area.width, bottom.saturating_sub(top)),
    }
}

pub(crate) fn render_brain(state: &BrainState, area: Rect, buf: &mut Buffer) {
    let area = area.intersection(buf.area);
    if area.width == 0 || area.height == 0 {
        return;
    }
    if state.caps.ascii_only {
        render_ascii(state, area, buf);
        return;
    }

    let (right_core, right_hi) = right_palette(state.stand_in);
    let has_gist = state.spark.as_ref().is_some_and(|s| s.gist.is_some());
    let large_wordmark = uses_large_wordmark(state, area);
    let crown_reserve: u16 = if has_gist {
        2
    } else if state.show_wordmark {
        if large_wordmark { 3 } else { 1 }
    } else {
        0
    };
    let limbs_reserve: u16 = if state.limbs.is_empty() { 0 } else { 3 };

    let morph_f = effective_morph(state);
    let is_compact = morph_f <= 0.35;
    let (target_w, target_h) = if let Some(m) = state.morph {
        morph_dims(m)
    } else if is_compact {
        (COMPACT_W, COMPACT_H)
    } else {
        (HERO_W, HERO_H)
    };

    let avail_w = area.width.saturating_sub(2);
    let avail_h = area.height.saturating_sub(crown_reserve + limbs_reserve);
    let bw = target_w.min(avail_w);
    let bh = target_h.min(avail_h);

    enum MeshChoice<'a> {
        Static(&'a BrainMesh),
        Cached { w: u16, h: u16, compact: bool },
    }

    let mesh_choice: Option<MeshChoice<'_>> = if let Some(m) = state.morph {
        if avail_w >= target_w && avail_h >= target_h {
            Some(MeshChoice::Static(morph_mesh(m)))
        } else if is_compact {
            if bw >= 8 && bh >= 3 {
                Some(MeshChoice::Cached {
                    w: bw,
                    h: bh,
                    compact: true,
                })
            } else {
                None
            }
        } else if bw >= 22 && bh >= 10 {
            Some(MeshChoice::Cached {
                w: bw,
                h: bh,
                compact: false,
            })
        } else if bw >= 10 && bh >= 4 {
            Some(MeshChoice::Cached {
                w: bw,
                h: bh,
                compact: true,
            })
        } else {
            None
        }
    } else if is_compact {
        if bw == COMPACT_W && bh == COMPACT_H {
            Some(MeshChoice::Static(compact_mesh()))
        } else if bw >= 8 && bh >= 3 {
            Some(MeshChoice::Cached {
                w: bw,
                h: bh,
                compact: true,
            })
        } else {
            None
        }
    } else if bw == HERO_W && bh == HERO_H {
        Some(MeshChoice::Static(hero_mesh()))
    } else if bw >= 22 && bh >= 10 {
        Some(MeshChoice::Cached {
            w: bw,
            h: bh,
            compact: false,
        })
    } else if bw >= 10 && bh >= 4 {
        Some(MeshChoice::Cached {
            w: bw,
            h: bh,
            compact: true,
        })
    } else {
        None
    };

    let (actual_w, actual_h) = match mesh_choice {
        Some(MeshChoice::Static(m)) => (m.w, m.rows),
        Some(MeshChoice::Cached { w, h, compact }) => {
            with_cached_shrunk_mesh(w, h, compact, |m| (m.w, m.rows))
        }
        None => (0, 0),
    };
    let c0 = area.width.saturating_sub(actual_w) / 2;
    let r0 = plan_layout(state, area).brain.y - area.y;

    let wordmark_y = if state.show_wordmark && !has_gist {
        Some(r0.saturating_sub(if large_wordmark { 3 } else { 1 }))
    } else {
        None
    };

    let halo_center = wordmark_y.filter(|_| large_wordmark).map(|wy| {
        (
            f32::from(c0) + f32::from(actual_w) * 0.5,
            f32::from(wy) + 1.5,
        )
    });

    let mut overlays = Vec::new();
    SCRATCH_CANVAS.with(|cell| {
        let mut guard = cell.borrow_mut();
        let tier = state.caps.color;
        let canvas = if tier == ColorTier::TrueColor {
            let la = state.left_activity.clamp(0.0, 1.0);
            let ra = state.right_activity.clamp(0.0, 1.0);
            let tension = state.tension.clamp(0.0, 1.0);
            let q_morph = (morph_f * 12.0).round() as u8;
            let q_la = (la * 20.0).round() as u8;
            let q_ra = (ra * 20.0).round() as u8;
            let q_tension = (tension * 10.0).round() as u8;
            let key = GlowKey {
                w: area.width,
                h: area.height,
                q_morph,
                c0,
                r0,
                bw: actual_w,
                bh: actual_h,
                stand_in: state.stand_in,
                q_la,
                q_ra,
                q_tension,
            };
            let n = usize::from(area.width) * usize::from(area.height);
            GLOW_CACHE.with(|cache_cell| {
                let mut cache = cache_cell.borrow_mut();
                let hit = cache
                    .as_ref()
                    .is_some_and(|(k, bg)| *k == key && bg.len() == n);
                if !hit {
                    GLOW_SCRATCH.with(|scratch_cell| {
                        let mut scratch = scratch_cell.borrow_mut();
                        let bg = bg_rgb();
                        scratch.resize(n, bg);
                        scratch.fill(bg);
                        paint_stage_glow(
                            &mut scratch[..n],
                            area,
                            f32::from(q_morph) / 12.0,
                            c0,
                            r0,
                            actual_w,
                            actual_h,
                            right_core,
                            0.5,
                            f32::from(q_la) / 20.0,
                            f32::from(q_ra) / 20.0,
                            f32::from(q_tension) / 10.0,
                        );
                        let quant = |rgb: &[f32; 3]| {
                            Color::Rgb(
                                (rgb[0] + 0.5).clamp(0.0, 255.0) as u8,
                                (rgb[1] + 0.5).clamp(0.0, 255.0) as u8,
                                (rgb[2] + 0.5).clamp(0.0, 255.0) as u8,
                            )
                        };
                        match cache.as_mut() {
                            Some((k, cached_bg)) => {
                                *k = key;
                                cached_bg.clear();
                                cached_bg.extend(scratch[..n].iter().map(quant));
                            }
                            None => {
                                let cached_bg = scratch[..n].iter().map(quant).collect();
                                *cache = Some((key, cached_bg));
                            }
                        }
                    });
                }
                let cached = cache.as_ref().map(|(_, bg)| bg.as_slice());
                let c = guard.get_or_insert_with(|| StageCanvas::new(area, tier));
                c.reset_with_bg(area, tier, cached);
                c
            })
        } else {
            let c = guard.get_or_insert_with(|| StageCanvas::new(area, tier));
            c.reset_with_bg(area, tier, None);
            c
        };

        if state.wake_pulse > 0.001 && state.wake_pulse < 0.999 && actual_w > 0 && actual_h > 0 {
            let front = 1.15 - state.wake_pulse * 1.30;
            let cx = f32::from(c0) + f32::from(actual_w) * 0.5;
            let cy = f32::from(r0) + f32::from(actual_h) * front.clamp(0.0, 1.0);
            canvas.glow(
                cx,
                cy,
                (f32::from(actual_w) * 0.45).max(4.0),
                2.4,
                theme::IRIS,
                0.14 * (1.0 - state.wake_pulse * 0.5),
            );
        }

        match mesh_choice {
            Some(MeshChoice::Static(mesh)) => {
                paint_mesh(
                    canvas,
                    mesh,
                    c0,
                    r0,
                    state,
                    right_core,
                    right_hi,
                    halo_center,
                );
            }
            Some(MeshChoice::Cached { w, h, compact }) => {
                with_cached_shrunk_mesh(w, h, compact, |mesh| {
                    paint_mesh(
                        canvas,
                        mesh,
                        c0,
                        r0,
                        state,
                        right_core,
                        right_hi,
                        halo_center,
                    );
                });
            }
            None => {}
        }

        paint_particles(canvas, state, right_core);

        paint_spark(
            canvas,
            state,
            c0,
            r0,
            actual_w.max(12),
            actual_h.max(4),
            right_core,
            right_hi,
            &mut overlays,
        );

        let stem_x = f32::from(c0) + f32::from(actual_w) * 0.5;
        let stem_y = f32::from(r0 + actual_h);
        let mut axon_overlays =
            axons::render_axons(canvas, &state.limbs, stem_x, stem_y, state.t, false);
        overlays.append(&mut axon_overlays);

        flush_canvas(canvas, buf);
    });

    for ov in &overlays {
        put_overlay(buf, area, state.caps.color, ov);
    }
    if let Some(wy) = wordmark_y {
        if large_wordmark {
            draw_large_wordmark(buf, area, state.caps.color, wy);
        } else {
            draw_wordmark(buf, area, state.caps.color, wy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::{BrainState, Spark, SparkDir};

    #[test]
    fn shrunk_mesh_cache_hits_and_misses() {
        let (w1, h1) = with_cached_shrunk_mesh(16, 6, true, |m| (m.w, m.rows));
        assert_eq!((w1, h1), (16, 6));
        let (w2, h2) = with_cached_shrunk_mesh(16, 6, true, |m| (m.w, m.rows));
        assert_eq!((w2, h2), (16, 6));
        let (w3, h3) = with_cached_shrunk_mesh(20, 7, true, |m| (m.w, m.rows));
        assert_eq!((w3, h3), (20, 7));
    }

    fn base_state() -> BrainState {
        BrainState {
            mode: BrainMode::Hero,
            t: 0.0,
            left_activity: 0.0,
            right_activity: 0.0,
            spark: None,
            limbs: Vec::new(),
            show_wordmark: false,
            stand_in: false,
            tension: 0.0,
            morph: None,
            wake_pulse: 0.0,
            caps: crate::brain::RenderCaps {
                color: ColorTier::TrueColor,
                ascii_only: false,
            },
        }
    }

    #[test]
    fn render_brain_never_panics_at_tiny_sizes() {
        for (w, h) in [(0, 0), (1, 1), (20, 5)] {
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            let state = BrainState {
                mode: BrainMode::Compact,
                show_wordmark: true,
                ..base_state()
            };
            render_brain(&state, area, &mut buf);
        }
    }

    #[test]
    fn spark_gist_hides_wordmark() {
        let area = Rect::new(0, 0, 80, 20);
        let mut buf = Buffer::empty(area);
        let state = BrainState {
            mode: BrainMode::Hero,
            show_wordmark: true,
            spark: Some(Spark {
                dir: SparkDir::LeftToRight,
                progress: 0.5,
                gist: Some("sync check".into()),
            }),
            ..base_state()
        };
        render_brain(&state, area, &mut buf);
        let text: String = (0..area.height)
            .flat_map(|y| (0..area.width).map(move |x| (x, y)))
            .map(|(x, y)| buf[(x, y)].symbol())
            .collect();
        assert!(text.contains("sync check"));
        assert!(!text.contains("Big Brain"));
    }

    #[test]
    fn compact_header_particles_skip_border_rows() {
        let area = Rect::new(0, 0, 60, 5);
        let mut canvas = StageCanvas::new(area, ColorTier::TrueColor);
        let state = BrainState {
            mode: BrainMode::Compact,
            t: 1.5,
            ..base_state()
        };
        paint_particles(&mut canvas, &state, theme::GEMINI);
        let w = usize::from(area.width);
        let h = usize::from(area.height);
        for c in 0..w {
            assert_eq!(canvas.bm[c], 0, "top border row must stay clear");
            assert_eq!(
                canvas.bm[(h - 1) * w + c],
                0,
                "bottom border row must stay clear"
            );
        }
    }

    #[test]
    fn stage_edge_bg_stays_steady_across_breathing() {
        let area = Rect::new(0, 0, 120, 32);
        let mut buf_a = Buffer::empty(area);
        let mut buf_b = Buffer::empty(area);
        let state_a = BrainState {
            mode: BrainMode::Hero,
            t: 1.0,
            left_activity: 0.4,
            right_activity: 0.4,
            ..base_state()
        };
        let state_b = BrainState {
            t: 2.5,
            ..state_a.clone()
        };
        render_brain(&state_a, area, &mut buf_a);
        render_brain(&state_b, area, &mut buf_b);
        for x in 0..area.width {
            assert_eq!(
                buf_a[(x, 0)].bg,
                buf_b[(x, 0)].bg,
                "top stage edge bg stepped at x={x}"
            );
            assert_eq!(
                buf_a[(x, area.height - 1)].bg,
                buf_b[(x, area.height - 1)].bg,
                "bottom stage edge bg stepped at x={x}"
            );
        }
        for y in 0..area.height {
            assert_eq!(
                buf_a[(0, y)].bg,
                buf_b[(0, y)].bg,
                "left stage edge bg stepped at y={y}"
            );
            assert_eq!(
                buf_a[(area.width - 1, y)].bg,
                buf_b[(area.width - 1, y)].bg,
                "right stage edge bg stepped at y={y}"
            );
        }
    }
}
