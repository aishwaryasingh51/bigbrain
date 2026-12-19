//! Organic 2x4 Braille nerve axons, dendrite wisps, directional pulses,
//! and synaptic tip labels fanning below the brainstem.

use super::{Limb, Pool};
use crate::theme::{self, ColorTier};
use ratatui::layout::Rect;
use ratatui::style::Color;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::geometry::{BRAILLE_BIT, h2, sstep};

/// 2x4 Braille sub-pixel and TrueColor background canvas for the stage `Rect`.
pub(crate) struct StageCanvas {
    pub area: Rect,
    pub tier: ColorTier,
    pub bg: Vec<Color>,
    pub bm: Vec<u8>,
    pub dcol: Vec<(Color, f32)>,
    pub no_p: Vec<bool>,
}

impl StageCanvas {
    pub(crate) fn new(area: Rect, tier: ColorTier) -> Self {
        let n = usize::from(area.width) * usize::from(area.height);
        Self {
            area,
            tier,
            bg: if tier == ColorTier::TrueColor {
                vec![theme::BG; n]
            } else {
                Vec::new()
            },
            bm: vec![0; n],
            dcol: vec![(theme::BG, 0.0); n],
            no_p: vec![false; n],
        }
    }

    pub(crate) fn reset_with_bg(
        &mut self,
        area: Rect,
        tier: ColorTier,
        cached_bg: Option<&[Color]>,
    ) {
        self.area = area;
        self.tier = tier;
        let n = usize::from(area.width) * usize::from(area.height);
        if tier == ColorTier::TrueColor {
            match cached_bg {
                Some(slice) if slice.len() == n => {
                    self.bg.resize(n, theme::BG);
                    self.bg.copy_from_slice(slice);
                }
                _ => {
                    self.bg.resize(n, theme::BG);
                    self.bg.fill(theme::BG);
                }
            }
        } else {
            self.bg.clear();
        }
        self.bm.resize(n, 0);
        self.bm.fill(0);
        if self.dcol.len() < n {
            self.dcol.resize(n, (theme::BG, 0.0));
        }
        self.no_p.resize(n, false);
        self.no_p.fill(false);
    }

    #[inline]
    pub(crate) fn inb(&self, c: isize, r: isize) -> bool {
        c >= 0 && r >= 0 && c < self.area.width as isize && r < self.area.height as isize
    }

    /// Blend `col` over the existing background (keeps the stage glow underneath).
    #[inline]
    pub(crate) fn blend_bg(&mut self, c: isize, r: isize, col: Color, a: f32) {
        if self.tier != ColorTier::TrueColor || !self.inb(c, r) {
            return;
        }
        let i = (r as usize) * usize::from(self.area.width) + (c as usize);
        self.bg[i] = theme::lerp(self.bg[i], col, a.clamp(0.0, 1.0));
    }

    pub(crate) fn glow(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, col: Color, a: f32) {
        if self.tier != ColorTier::TrueColor || rx <= 0.0 || ry <= 0.0 || a <= 0.0 {
            return;
        }
        let Color::Rgb(cr, cg, cb) = col else {
            return;
        };
        let cr = f32::from(cr);
        let cg = f32::from(cg);
        let cb = f32::from(cb);
        let w = usize::from(self.area.width);
        let h = usize::from(self.area.height);
        if w == 0 || h == 0 {
            return;
        }
        let h_f = f32::from(self.area.height);
        let inv_rx = 1.0 / rx;
        let inv_ry = 1.0 / ry;
        let a = a.clamp(0.0, 1.0);

        let r0 = (cy - ry).floor().max(0.0) as isize;
        let r1 = (cy + ry).ceil().min(h_f - 1.0) as isize;
        if r1 < r0 {
            return;
        }
        for r in (r0 as usize)..=(r1 as usize) {
            let r_f = r as f32;
            let dy = (r_f + 0.5 - cy) * inv_ry;
            let dy2 = dy * dy;
            if dy2 >= 1.0 {
                continue;
            }
            let env_y = if self.area.height >= 5 {
                sstep(0.0, 2.5, r_f) * sstep(0.0, 2.5, (h_f - 1.0) - r_f)
            } else {
                1.0
            };
            if env_y <= 0.0 {
                continue;
            }
            let span_x = (1.0 - dy2).sqrt() * rx;
            let c0 = ((cx - span_x - 0.5).floor() as isize).max(0);
            let c1 = ((cx + span_x - 0.5).ceil() as isize).min(w as isize - 1);
            if c1 < c0 {
                continue;
            }
            let row_off = r * w;
            let base_a = a * env_y;
            for c in (c0 as usize)..=(c1 as usize) {
                let dx = (c as f32 + 0.5 - cx) * inv_rx;
                let d2 = dx * dx + dy2;
                if d2 >= 1.0 {
                    continue;
                }
                let u = 1.0 - d2;
                let falloff = u * u;
                let alpha = (base_a * falloff).clamp(0.0, 1.0);
                let px = &mut self.bg[row_off + c];
                if let Color::Rgb(br, bg, bb) = *px {
                    let r_out = f32::from(br) + (cr - f32::from(br)) * alpha;
                    let g_out = f32::from(bg) + (cg - f32::from(bg)) * alpha;
                    let b_out = f32::from(bb) + (cb - f32::from(bb)) * alpha;
                    *px = Color::Rgb(
                        (r_out + 0.5).clamp(0.0, 255.0) as u8,
                        (g_out + 0.5).clamp(0.0, 255.0) as u8,
                        (b_out + 0.5).clamp(0.0, 255.0) as u8,
                    );
                }
            }
        }
    }

    #[inline]
    pub(crate) fn dot(&mut self, sub_x: f32, sub_y: f32, col: Color) {
        let xi = sub_x.floor() as isize;
        let yi = sub_y.floor() as isize;
        if xi < 0 || yi < 0 {
            return;
        }
        let c = xi >> 1;
        let r = yi >> 2;
        if !self.inb(c, r) {
            return;
        }
        let i = (r as usize) * usize::from(self.area.width) + (c as usize);
        let bit = BRAILLE_BIT[(xi as usize) & 1][(yi as usize) & 3];
        let l = color_lum(col);
        let prev = self.bm[i];
        self.bm[i] = prev | bit;
        if prev == 0 || l >= self.dcol[i].1 {
            self.dcol[i] = (col, l);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn blend_glow_f32(
    bg: &mut [[f32; 3]],
    area: Rect,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    col: Color,
    a: f32,
) {
    if rx <= 0.0 || ry <= 0.0 || a <= 0.0 {
        return;
    }
    let Color::Rgb(cr, cg, cb) = col else {
        return;
    };
    let cr = f32::from(cr);
    let cg = f32::from(cg);
    let cb = f32::from(cb);
    let w = usize::from(area.width);
    let h = usize::from(area.height);
    if w == 0 || h == 0 || bg.len() < w * h {
        return;
    }
    let h_f = f32::from(area.height);
    let inv_rx = 1.0 / rx;
    let inv_ry = 1.0 / ry;
    let a = a.clamp(0.0, 1.0);

    let r0 = (cy - ry).floor().max(0.0) as isize;
    let r1 = (cy + ry).ceil().min(h_f - 1.0) as isize;
    if r1 < r0 {
        return;
    }
    for r in (r0 as usize)..=(r1 as usize) {
        let r_f = r as f32;
        let dy = (r_f + 0.5 - cy) * inv_ry;
        let dy2 = dy * dy;
        if dy2 >= 1.0 {
            continue;
        }
        let env_y = if area.height >= 5 {
            sstep(0.0, 2.5, r_f) * sstep(0.0, 2.5, (h_f - 1.0) - r_f)
        } else {
            1.0
        };
        if env_y <= 0.0 {
            continue;
        }
        let span_x = (1.0 - dy2).sqrt() * rx;
        let c0 = ((cx - span_x - 0.5).floor() as isize).max(0);
        let c1 = ((cx + span_x - 0.5).ceil() as isize).min(w as isize - 1);
        if c1 < c0 {
            continue;
        }
        let row_off = r * w;
        let base_a = a * env_y;
        for c in (c0 as usize)..=(c1 as usize) {
            let dx = (c as f32 + 0.5 - cx) * inv_rx;
            let d2 = dx * dx + dy2;
            if d2 >= 1.0 {
                continue;
            }
            let u = 1.0 - d2;
            let falloff = u * u;
            let alpha = (base_a * falloff).clamp(0.0, 1.0);
            let px = &mut bg[row_off + c];
            px[0] += (cr - px[0]) * alpha;
            px[1] += (cg - px[1]) * alpha;
            px[2] += (cb - px[2]) * alpha;
        }
    }
}

#[inline]
fn color_lum(c: Color) -> f32 {
    match c {
        Color::Rgb(r, g, b) => f32::from(r) * 0.3 + f32::from(g) * 0.59 + f32::from(b) * 0.11,
        _ => 0.0,
    }
}

/// A travelling glow along a curve: sharp head at `pos`, a longer fading tail
/// behind it (towards smaller `t`). `width` is the head half-width.
#[derive(Clone, Copy)]
pub(crate) struct Pulse {
    pub pos: f32,
    pub width: f32,
    /// Travelling towards smaller `t` (a return impulse): the tail trails at larger `t`.
    pub rev: bool,
}

impl Pulse {
    /// Brightness `0..=1` of the pulse at curve parameter `t`.
    #[inline]
    fn k(self, t: f32) -> f32 {
        let d = if self.rev { self.pos - t } else { t - self.pos };
        let k = if d >= 0.0 {
            1.0 - d / (self.width * 0.55)
        } else {
            1.0 - (-d) / (self.width * 2.4)
        };
        let k = k.clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    }
}

#[inline]
pub(crate) fn bz(p: [[f32; 2]; 4], t: f32) -> [f32; 2] {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    [
        a * p[0][0] + b * p[1][0] + c * p[2][0] + d * p[3][0],
        a * p[0][1] + b * p[1][1] + c * p[2][1] + d * p[3][1],
    ]
}

pub(crate) fn trace_curve(
    canvas: &mut StageCanvas,
    p: [[f32; 2]; 4],
    color_fn: impl Fn(f32) -> Color,
    a0: f32,
    a1: f32,
    pulse: Option<Pulse>,
    max_t: f32,
) {
    let max_t = max_t.clamp(0.0, 1.0);
    if max_t <= 0.0 {
        return;
    }
    let mut len = 0.0_f32;
    for k in 0..3 {
        let dx = (p[k + 1][0] - p[k][0]) * 2.0;
        let dy = (p[k + 1][1] - p[k][1]) * 4.0;
        len += dx.hypot(dy);
    }
    let steps = ((len * 1.3 * max_t).ceil().max(1.0)) as usize;
    for i in 0..=steps {
        let t = (i as f32 / steps as f32) * max_t;
        let pt = bz(p, t);
        let mut a = a0 + (a1 - a0) * t;
        let mut col = color_fn(t);
        if let Some(pul) = pulse {
            let k = pul.k(t);
            if k > 0.0 {
                a = (a + k * 0.85).min(1.0);
                col = theme::lerp(col, Color::Rgb(255, 255, 255), k * k * 0.6);
            }
        }
        canvas.dot(
            pt[0] * 2.0,
            pt[1] * 4.0,
            theme::lerp(theme::BG, col, a.clamp(0.0, 1.0)),
        );
    }
    if let Some(pul) = pulse
        && pul.pos > 0.0
        && pul.pos <= max_t
    {
        let head = bz(p, pul.pos);
        canvas.glow(head[0], head[1] + 0.3, 2.6, 1.4, color_fn(pul.pos), 0.16);
    }
}

fn draw_axon(
    canvas: &mut StageCanvas,
    p: [[f32; 2]; 4],
    col: Color,
    seed: f32,
    pulse: Option<Pulse>,
    reach: f32,
    fade: f32,
) {
    let reach = reach.clamp(0.0, 1.0);
    let fade = fade.clamp(0.0, 1.0);
    if reach <= 0.0 || fade <= 0.01 {
        return;
    }
    trace_curve(canvas, p, |_| col, 0.95 * fade, 0.5 * fade, pulse, reach);
    for (j, tt) in [0.22_f32, 0.40, 0.58, 0.75].into_iter().enumerate() {
        if tt > reach {
            continue;
        }
        let sub_reach = ((reach - tt) / 0.18).clamp(0.0, 1.0);
        if sub_reach <= 0.0 {
            continue;
        }
        let b = bz(p, tt);
        let b2 = bz(p, (tt + 0.02).min(1.0));
        let sg = if (j + seed as usize).is_multiple_of(2) {
            -1.0_f32
        } else {
            1.0_f32
        };
        let jf = j as f32;
        let e = [
            b[0] + sg * (3.5 + 3.0 * h2(jf, seed, 1.0)),
            b[1] + 2.2 + 1.8 * h2(jf, seed, 2.0),
        ];
        let q = [
            b,
            [b[0] + sg * 0.5 + (b2[0] - b[0]) * 8.0, b[1] + 1.2],
            [e[0] - sg * 2.2, e[1] - 1.3],
            e,
        ];
        trace_curve(canvas, q, |_| col, 0.5 * fade, 0.12 * fade, None, sub_reach);
        if sub_reach > 0.6 {
            let sub2_reach = ((sub_reach - 0.6) / 0.4).clamp(0.0, 1.0);
            let m = bz(q, 0.6);
            let e2 = [
                m[0] + sg * (2.0 + 2.0 * h2(jf, seed, 5.0)),
                m[1] + 1.4 + h2(jf, seed, 6.0),
            ];
            trace_curve(
                canvas,
                [
                    m,
                    [m[0] + sg * 0.5, m[1] + 0.6],
                    [e2[0] - sg, e2[1] - 0.6],
                    e2,
                ],
                |_| col,
                0.35 * fade,
                0.08 * fade,
                None,
                sub2_reach,
            );
        }
    }
}

/// Text overlay item emitted by axon rendering, drawn after Braille flush.
pub(crate) struct TextOverlay {
    pub x: u16,
    pub y: u16,
    pub text: String,
    pub color: Color,
    pub bold: bool,
    pub centred: bool,
}

pub(crate) fn pool_color(pool: Pool) -> Color {
    match pool {
        Pool::Claude => theme::CLAUDE,
        Pool::Gemini => theme::GEMINI,
        Pool::AgyClaude => theme::IRIS,
    }
}

fn fan_positions(count: usize) -> &'static [f32] {
    match count {
        1 => &[0.0],
        2 => &[-1.0, 1.0],
        3 => &[-1.0, 0.0, 1.0],
        4 => &[-1.0, -0.35, 0.35, 1.0],
        _ => &[-1.0, -0.5, 0.0, 0.5, 1.0],
    }
}

fn format_tip_label(limb: &Limb, ascii: bool) -> String {
    let ok = if limb.done {
        if ascii { " ok" } else { " ✓" }
    } else {
        ""
    };
    let sep = if ascii { " - " } else { " · " };
    if limb.featured {
        format!(
            "{}{sep}{} ({:.1}s){ok}",
            limb.model, limb.job, limb.elapsed_secs
        )
    } else {
        format!("{}{ok}", limb.model)
    }
}

fn truncate_to_width(s: &str, max_w: usize, ellipsis: &str) -> String {
    let total_w: usize = s.chars().map(|c| c.width().unwrap_or(0)).sum();
    if total_w <= max_w {
        return s.to_string();
    }
    let ell_w: usize = ellipsis.chars().map(|c| c.width().unwrap_or(0)).sum();
    if max_w <= ell_w {
        let mut out = String::new();
        let mut w = 0usize;
        for ch in s.chars() {
            let cw = ch.width().unwrap_or(0);
            if w + cw > max_w {
                break;
            }
            out.push(ch);
            w += cw;
        }
        return out;
    }
    let budget = max_w - ell_w;
    let mut out = String::new();
    let mut w = 0usize;
    for ch in s.chars() {
        let cw = ch.width().unwrap_or(0);
        if w + cw > budget {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push_str(ellipsis);
    out
}

/// Truncate a tip label to `max_w`, keeping a trailing ` (12.3s)` timer when
/// the limb is featured and the slot is wide enough (`>= 14` columns).
fn truncate_label_keeping_timer(raw: &str, max_w: usize, keep_timer: bool) -> String {
    if raw.width() <= max_w {
        return raw.to_string();
    }
    if keep_timer
        && max_w >= 14
        && let Some(idx) = raw.rfind(" (")
    {
        let suffix = &raw[idx..];
        if suffix.ends_with("s)") {
            let suffix_w = suffix.width();
            if suffix_w + 2 <= max_w {
                let prefix_budget = max_w - suffix_w;
                let mut out = truncate_to_width(&raw[..idx], prefix_budget, "…");
                out.push_str(suffix);
                return out;
            }
        }
    }
    truncate_to_width(raw, max_w, "…")
}

/// Render up to 5 nerve axons fanning below the brainstem and collect tip/badge overlays.
pub(crate) fn render_axons(
    canvas: &mut StageCanvas,
    limbs: &[Limb],
    stem_x: f32,
    stem_y: f32,
    t: f32,
    ascii: bool,
) -> Vec<TextOverlay> {
    let mut overlays = Vec::new();
    if limbs.is_empty() || canvas.area.width < 4 || canvas.area.height == 0 {
        return overlays;
    }

    let shown = limbs.len().min(5);
    let badge = limbs.len() > 5;
    let h = canvas.area.height;
    let w = canvas.area.width;
    let stem_yu = (stem_y.round() as u16).min(h.saturating_sub(1));
    let avail_below = h.saturating_sub(stem_yu);

    // Full Bezier axons when there is enough vertical room below the brainstem.
    if avail_below >= 4 && !ascii {
        let margin = if w >= 48 {
            14.0
        } else if w >= 28 {
            8.0
        } else {
            3.0
        };
        let max_span = (f32::from(w) * 0.5 - margin).clamp(0.0, 44.0);
        let fracs = fan_positions(shown);
        let tip_xs: Vec<f32> = fracs
            .iter()
            .take(shown)
            .map(|&frac| (stem_x + frac * max_span).clamp(2.0, f32::from(w.saturating_sub(3))))
            .collect();
        let raw_labels: Vec<String> = limbs
            .iter()
            .take(shown)
            .map(|limb| format_tip_label(limb, false))
            .collect();
        let adjacent_touch = shown >= 2
            && (0..shown - 1).any(|i| {
                let needed = (raw_labels[i].width() + raw_labels[i + 1].width()) as f32 * 0.5 + 1.0;
                (tip_xs[i + 1] - tip_xs[i]) < needed
            });
        let stagger = avail_below >= 5 && (shown >= 3 || adjacent_touch);
        let reserve_bottom = if stagger { 3_u16 } else { 2_u16 }; // tip row + label row(s)
        let max_axon_h = avail_below.saturating_sub(reserve_bottom).clamp(2, 8);
        let tip_y = stem_y + f32::from(max_axon_h);
        let tip_yu = (tip_y.floor() as u16).min(h.saturating_sub(if stagger { 3 } else { 2 }));
        let label_yu = (tip_yu + 1).min(h.saturating_sub(1));
        let tip_xus: Vec<u16> = tip_xs
            .iter()
            .map(|&x| (x.round() as u16).min(w.saturating_sub(1)))
            .collect();
        let label_ys: Vec<u16> = (0..shown)
            .map(|i| {
                if stagger && i % 2 == 1 {
                    (tip_yu + 2).min(h.saturating_sub(1))
                } else {
                    label_yu
                }
            })
            .collect();
        let margin_l = if w <= 2 { 0 } else { 1 };
        let margin_r = if w <= 2 { w } else { w - 1 };

        for (i, (limb, &tip_x)) in limbs.iter().take(shown).zip(tip_xs.iter()).enumerate() {
            let col = pool_color(limb.pool);
            let dx = tip_x - stem_x;
            let dy = tip_y - stem_y;

            let p = if dx.abs() < 1.5 {
                [
                    [stem_x, stem_y],
                    [stem_x - 3.0, stem_y + dy * 0.35],
                    [stem_x + 3.0, stem_y + dy * 0.70],
                    [tip_x, tip_y],
                ]
            } else {
                [
                    [stem_x, stem_y],
                    [stem_x + dx * 0.05, stem_y + dy * 0.55],
                    [tip_x, stem_y + dy * 0.25],
                    [tip_x, tip_y],
                ]
            };

            let (reach, fade, pulse, tip_alpha, label_alpha, reception_glow) = if limb.done {
                let dp = if limb.progress >= 0.999 {
                    0.30
                } else {
                    limb.progress.clamp(0.0, 1.0)
                };
                if dp <= 0.45 {
                    let pulse_pos = 1.0 - (dp / 0.45);
                    let reception = sstep(0.28, 0.45, dp);
                    (
                        1.0_f32,
                        1.0_f32,
                        Some(Pulse {
                            pos: pulse_pos,
                            width: 0.14,
                            rev: true,
                        }),
                        0.95_f32,
                        1.0_f32,
                        reception,
                    )
                } else {
                    let r = ((dp - 0.45) / 0.55).clamp(0.0, 1.0);
                    let reach = 1.0 - sstep(0.0, 1.0, r);
                    let fade = (1.0 - r).powf(1.3);
                    let lab_a = if r >= 0.72 {
                        0.0
                    } else {
                        1.0 - sstep(0.35, 0.72, r)
                    };
                    let reception = 1.0 - sstep(0.0, 0.30, r);
                    (reach, fade, None, fade, lab_a, reception)
                }
            } else {
                let reach = crate::motion::ease_out_cubic(limb.progress.clamp(0.0, 1.0));
                let phase = (i as f32) * 0.27;
                let pulse_pos = ((t * 0.33 + phase).rem_euclid(1.0)) * reach.max(0.05);
                let base_a = if limb.featured { 1.0 } else { 0.75 };
                let lab_a = sstep(0.42, 0.85, reach);
                (
                    reach,
                    1.0_f32,
                    Some(Pulse {
                        pos: pulse_pos,
                        width: 0.10,
                        rev: false,
                    }),
                    base_a * sstep(0.05, 0.25, reach),
                    lab_a,
                    0.0_f32,
                )
            };

            draw_axon(canvas, p, col, (i + 1) as f32, pulse, reach, fade);

            if reception_glow > 0.01 {
                canvas.glow(stem_x, stem_y, 2.6, 1.2, col, 0.10 * reception_glow);
            }

            let tip_pt = bz(p, reach);
            if tip_alpha > 0.04 {
                // Keep tip halo tight and steady so it never pulses a wide bg block
                // or bleeds onto the label row below.
                canvas.glow(
                    tip_pt[0],
                    tip_pt[1],
                    2.4,
                    1.1,
                    col,
                    (0.09 * tip_alpha).min(0.11),
                );
                let tip_glyph = if limb.done { "✦" } else { "◉" };
                let tip_col = theme::lerp(
                    theme::BG,
                    theme::lerp(col, Color::Rgb(255, 255, 255), 0.35 * tip_alpha),
                    tip_alpha.clamp(0.0, 1.0),
                );
                let cur_tip_xu = (tip_pt[0].round() as u16).min(w.saturating_sub(1));
                let cur_tip_yu = (tip_pt[1].floor() as u16).min(tip_yu);
                overlays.push(TextOverlay {
                    x: cur_tip_xu,
                    y: cur_tip_yu,
                    text: tip_glyph.to_string(),
                    color: tip_col,
                    bold: true,
                    centred: false,
                });
            }

            if label_alpha > 0.05 {
                let tip_xu = tip_xus[i];
                let ly = label_ys[i];
                let mut left_bound = margin_l;
                let mut right_bound = margin_r;
                for j in 0..shown {
                    if j != i && label_ys[j] == ly {
                        let ox = tip_xus[j];
                        let mid = u16::midpoint(tip_xu, ox);
                        if j < i {
                            left_bound = left_bound.max(mid.saturating_add(1));
                        } else {
                            right_bound = right_bound.min(mid);
                        }
                    }
                }
                let slot_w = usize::from(right_bound.saturating_sub(left_bound));
                let label = truncate_label_keeping_timer(&raw_labels[i], slot_w, limb.featured);
                let label_w = label.width().min(slot_w) as u16;
                let max_x0 = right_bound.saturating_sub(label_w);
                let x0 = (i32::from(tip_xu) - i32::from(label_w / 2))
                    .clamp(i32::from(left_bound), i32::from(max_x0))
                    as u16;
                let base_lab_col = if limb.featured {
                    col
                } else {
                    theme::lerp(col, theme::BG, 0.08)
                };
                let lab_col = theme::lerp(theme::BG, base_lab_col, label_alpha.clamp(0.0, 1.0));
                overlays.push(TextOverlay {
                    x: x0,
                    y: ly,
                    text: label,
                    color: lab_col,
                    bold: false,
                    centred: false,
                });
            }
        }

        if badge {
            let by = (stem_yu + 1).min(h.saturating_sub(1));
            overlays.push(TextOverlay {
                x: (stem_x.round() as u16).min(w.saturating_sub(1)),
                y: by,
                text: format!("+{}", limbs.len() - 5),
                color: theme::MUTED,
                bold: false,
                centred: true,
            });
        }
        return overlays;
    }

    // Compact / ASCII fallback: stacked centred tip rows below the brainstem.
    let mut y = stem_yu.min(h.saturating_sub(1));
    if ascii && avail_below >= 3 && shown > 1 {
        let stem_xu = (stem_x.round() as u16).min(w.saturating_sub(1));
        overlays.push(TextOverlay {
            x: stem_xu,
            y,
            text: "/|\\".to_string(),
            color: theme::MUTED,
            bold: false,
            centred: true,
        });
        y = (y + 1).min(h.saturating_sub(1));
    }

    let cx = w / 2;
    let visible: Vec<&Limb> = limbs
        .iter()
        .filter(|limb| !(limb.done && limb.progress < 0.999 && limb.progress > 0.85))
        .collect();
    let fit_rows = usize::from(h.saturating_sub(y));
    let total = visible.len();
    if fit_rows == 0 || total == 0 {
        return overlays;
    }

    let max_label_w = usize::from(w.saturating_sub(2)).max(1);
    let format_limb = |limb: &Limb, budget: usize| -> (String, Color, bool) {
        let col = pool_color(limb.pool);
        let glyph = match (limb.done, ascii) {
            (true, true) => "*",
            (true, false) => "✦",
            (false, true) => "o",
            (false, false) => "◉",
        };
        let label = truncate_to_width(
            &format!("{glyph} {}", format_tip_label(limb, ascii)),
            budget,
            "…",
        );
        let lab_col = if limb.featured {
            col
        } else {
            theme::lerp(col, theme::BG, 0.10)
        };
        (label, lab_col, limb.featured)
    };

    if total > fit_rows && fit_rows == 1 {
        let more = format!(" +{}", total - 1);
        let budget = max_label_w.saturating_sub(more.width()).max(1);
        let (mut label, lab_col, is_bold) = format_limb(visible[0], budget);
        label.push_str(&more);
        overlays.push(TextOverlay {
            x: cx,
            y,
            text: label,
            color: lab_col,
            bold: is_bold,
            centred: true,
        });
        return overlays;
    }

    let overflow = total > fit_rows;
    let limb_rows = if overflow { fit_rows - 1 } else { total };
    for limb in visible.iter().take(limb_rows) {
        let (label, lab_col, is_bold) = format_limb(limb, max_label_w);
        overlays.push(TextOverlay {
            x: cx,
            y,
            text: label,
            color: lab_col,
            bold: is_bold,
            centred: true,
        });
        y = y.saturating_add(1);
    }

    if overflow && y < h {
        let hidden = total - limb_rows;
        overlays.push(TextOverlay {
            x: cx,
            y,
            text: format!("+{hidden} more"),
            color: theme::MUTED,
            bold: false,
            centred: true,
        });
    }

    overlays
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_limb(model: &str, job: &str, featured: bool) -> Limb {
        Limb {
            pool: Pool::Gemini,
            model: model.to_string(),
            job: job.to_string(),
            progress: 1.0,
            elapsed_secs: 1.2,
            featured,
            done: false,
        }
    }

    #[test]
    fn truncate_to_width_respects_budget() {
        assert_eq!(truncate_to_width("hello", 10, "…"), "hello");
        assert_eq!(truncate_to_width("hello world", 6, "…"), "hello…");
        assert_eq!(truncate_to_width("abcdef", 1, "…"), "a");
    }

    #[test]
    fn five_limbs_stagger_and_truncate_labels() {
        let area = Rect::new(0, 0, 80, 12);
        let mut canvas = StageCanvas::new(area, ColorTier::TrueColor);
        let limbs = vec![
            mk_limb("flash-lite", "inspecting alpha", true),
            mk_limb("hydrogen", "editing beta", true),
            mk_limb("sonnet", "reviewing gamma", true),
            mk_limb("opus", "checking delta", true),
            mk_limb("helium", "testing epsilon", true),
        ];
        let overlays = render_axons(&mut canvas, &limbs, 40.0, 2.0, 1.0, false);
        let labels: Vec<&TextOverlay> = overlays
            .iter()
            .filter(|ov| !ov.centred && ov.text != "◉" && ov.text != "✦")
            .collect();
        assert_eq!(labels.len(), 5);
        let distinct_ys: std::collections::HashSet<u16> = labels.iter().map(|ov| ov.y).collect();
        assert_eq!(distinct_ys.len(), 2, "expected alternating label rows");
    }

    fn assert_no_overlap_or_clip(labels: &[&TextOverlay], w: u16) {
        let mut by_row: std::collections::HashMap<u16, Vec<(u16, u16, &str)>> =
            std::collections::HashMap::new();
        for ov in labels {
            let lw = ov.text.width() as u16;
            assert!(
                ov.x >= 1 && ov.x + lw < w,
                "label {:?} clipped at x={} w={} on stage width {}",
                ov.text,
                ov.x,
                lw,
                w
            );
            by_row
                .entry(ov.y)
                .or_default()
                .push((ov.x, ov.x + lw, ov.text.as_str()));
        }
        for (row, mut spans) in by_row {
            spans.sort_by_key(|s| s.0);
            for pair in spans.windows(2) {
                assert!(
                    pair[0].1 <= pair[1].0,
                    "overlap on row {row}: {:?} ({}..{}) vs {:?} ({}..{})",
                    pair[0].2,
                    pair[0].0,
                    pair[0].1,
                    pair[1].2,
                    pair[1].0,
                    pair[1].1
                );
            }
        }
    }

    #[test]
    fn single_featured_limb_near_right_edge_never_clips() {
        let area = Rect::new(0, 0, 90, 26);
        let mut canvas = StageCanvas::new(area, ColorTier::TrueColor);
        let limbs = vec![mk_limb(
            "hydrogen",
            "very long background verification job name",
            true,
        )];
        let overlays = render_axons(&mut canvas, &limbs, 86.0, 10.0, 1.0, false);
        let labels: Vec<&TextOverlay> = overlays
            .iter()
            .filter(|ov| !ov.centred && ov.text != "◉" && ov.text != "✦")
            .collect();
        assert_eq!(labels.len(), 1);
        assert_no_overlap_or_clip(&labels, area.width);
    }

    #[test]
    fn two_featured_limbs_never_overlap_or_clip() {
        for (w, h) in [(140_u16, 40_u16), (90, 26)] {
            let area = Rect::new(0, 0, w, h);
            let mut canvas = StageCanvas::new(area, ColorTier::TrueColor);
            let limbs = vec![
                mk_limb("opus", "checking architecture", true),
                mk_limb("neon", "auditing flicker", true),
            ];
            let overlays = render_axons(&mut canvas, &limbs, f32::from(w) * 0.5, 10.0, 1.0, false);
            let labels: Vec<&TextOverlay> = overlays
                .iter()
                .filter(|ov| !ov.centred && ov.text != "◉" && ov.text != "✦")
                .collect();
            assert_eq!(labels.len(), 2);
            assert_no_overlap_or_clip(&labels, w);
        }
    }

    #[test]
    fn five_featured_limbs_never_overlap_or_clip() {
        for (w, h) in [(140_u16, 40_u16), (90, 26)] {
            let area = Rect::new(0, 0, w, h);
            let mut canvas = StageCanvas::new(area, ColorTier::TrueColor);
            let limbs = vec![
                mk_limb("flash-lite", "inspecting alpha", true),
                mk_limb("hydrogen", "editing beta", true),
                mk_limb("sonnet", "reviewing gamma", true),
                mk_limb("opus", "checking delta", true),
                mk_limb("helium", "testing epsilon", true),
            ];
            let overlays = render_axons(&mut canvas, &limbs, f32::from(w) * 0.5, 10.0, 1.0, false);
            let labels: Vec<&TextOverlay> = overlays
                .iter()
                .filter(|ov| !ov.centred && ov.text != "◉" && ov.text != "✦")
                .collect();
            assert_eq!(labels.len(), 5);
            assert_no_overlap_or_clip(&labels, w);
        }
    }

    #[test]
    fn stacked_fallback_shows_overflow_count() {
        let limbs = vec![
            mk_limb("flash-lite", "inspecting alpha", true),
            mk_limb("hydrogen", "editing beta", true),
            mk_limb("sonnet", "reviewing gamma", true),
            mk_limb("opus", "checking delta", true),
        ];
        // cy = 2.0 -> avail_below = 1 (h = 4)
        let mut c1 = StageCanvas::new(Rect::new(0, 0, 80, 4), ColorTier::TrueColor);
        let ov1 = render_axons(&mut c1, &limbs, 40.0, 2.0, 1.0, false);
        let texts1: Vec<&str> = ov1.iter().map(|o| o.text.as_str()).collect();
        assert!(
            texts1.iter().any(|t| t.contains("+3")),
            "expected +3 in {texts1:?}"
        );

        // cy = 2.0 -> avail_below = 2 (h = 5)
        let mut c2 = StageCanvas::new(Rect::new(0, 0, 80, 5), ColorTier::TrueColor);
        let ov2 = render_axons(&mut c2, &limbs, 40.0, 2.0, 1.0, false);
        let texts2: Vec<&str> = ov2.iter().map(|o| o.text.as_str()).collect();
        assert!(
            texts2.iter().any(|t| t.contains("+2 more")),
            "expected +2 more in {texts2:?}"
        );
    }

    #[test]
    fn tiny_stages_never_panic() {
        let limbs = vec![mk_limb("opus", "checking", true)];
        for (w, h) in [(0_u16, 0_u16), (1, 1), (20, 5)] {
            let area = Rect::new(0, 0, w, h);
            let mut canvas = StageCanvas::new(area, ColorTier::TrueColor);
            let _ = render_axons(&mut canvas, &limbs, f32::from(w) * 0.5, 1.0, 1.0, false);
        }
    }

    #[test]
    fn tip_glow_stays_steady_across_time() {
        let area = Rect::new(0, 0, 90, 26);
        let limbs = vec![mk_limb("opus", "checking", true)];
        let mut canvas_a = StageCanvas::new(area, ColorTier::TrueColor);
        let mut canvas_b = StageCanvas::new(area, ColorTier::TrueColor);
        let _ = render_axons(&mut canvas_a, &limbs, 45.0, 10.0, 1.0, false);
        let _ = render_axons(&mut canvas_b, &limbs, 45.0, 10.0, 2.3, false);
        let w = usize::from(area.width);
        let label_row = 19_usize;
        for x in 0..w {
            let idx = label_row * w + x;
            assert_eq!(
                canvas_a.bg[idx], canvas_b.bg[idx],
                "label row bg glow shifted at x={x}"
            );
        }
    }
}
