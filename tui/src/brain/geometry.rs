//! Anatomical 2x4 Unicode Braille brain geometry, chamfer distance, and
//! explicit cubic Bezier gyri/sulci paths (Hero 44x20 and Compact 18x5).

use std::sync::OnceLock;

pub(crate) const HERO_W: u16 = 44;
pub(crate) const HERO_H: u16 = 20;
pub(crate) const COMPACT_W: u16 = 18;
pub(crate) const COMPACT_H: u16 = 5;

/// Standard Unicode Braille dot bitmask indexed by `[dx][dy]` (2x4 per cell).
pub(crate) const BRAILLE_BIT: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

/// Tissue type stored per sub-pixel and per cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Tissue {
    Empty = 0,
    Cerebrum = 1,
    Cerebellum = 2,
    Brainstem = 3,
}

impl Tissue {
    pub(crate) fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Cerebrum,
            2 => Self::Cerebellum,
            3 => Self::Brainstem,
            _ => Self::Empty,
        }
    }
}

/// Pre-indexed active Braille sub-pixel on an outline or sulcus/folia curve.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BrainDot {
    pub x: u16,
    pub y: u16,
    pub tissue: Tissue,
    pub is_outline: bool,
    pub dx: f32,
    pub au: f32,
    pub v: f32,
}

/// Precomputed cell-level and active-dot brain geometry.
pub(crate) struct BrainMesh {
    pub w: u16,
    pub rows: u16,
    pub c_typ: Vec<u8>,
    pub c_cov: Vec<f32>,
    pub c_dn: Vec<f32>,
    pub c_au: Vec<f32>,
    pub c_xs: Vec<f32>,
    pub c_v: Vec<f32>,
    pub filled_cells: Vec<usize>,
    pub dots: Vec<BrainDot>,
}

static HERO_MESH: OnceLock<BrainMesh> = OnceLock::new();
static COMPACT_MESH: OnceLock<BrainMesh> = OnceLock::new();

/// Number of morph steps between compact (0) and hero (`MORPH_LAST`).
pub(crate) const MORPH_LAST: usize = 12;

/// Linearly interpolated brain size for morph step `i` (0 compact .. 12 hero).
/// The first five steps keep the compact (S-curve) topology.
const fn morph_step(i: usize) -> (u16, u16, bool) {
    let n = MORPH_LAST;
    // Integer lerp with rounding: a + (b - a) * i / n.
    let w = COMPACT_W as usize + ((HERO_W - COMPACT_W) as usize * i * 2 + n) / (2 * n);
    let h = COMPACT_H as usize + ((HERO_H - COMPACT_H) as usize * i * 2 + n) / (2 * n);
    (w as u16, h as u16, i <= 4)
}

pub(crate) const MORPH_STEPS: [(u16, u16, bool); MORPH_LAST + 1] = {
    let mut out = [(0, 0, false); MORPH_LAST + 1];
    let mut i = 0;
    while i <= MORPH_LAST {
        out[i] = morph_step(i);
        i += 1;
    }
    out
};

static MORPH_MID: [OnceLock<BrainMesh>; MORPH_LAST - 1] =
    [const { OnceLock::new() }; MORPH_LAST - 1];

pub(crate) fn hero_mesh() -> &'static BrainMesh {
    HERO_MESH.get_or_init(|| build_brain(HERO_W, HERO_H, false))
}

pub(crate) fn compact_mesh() -> &'static BrainMesh {
    COMPACT_MESH.get_or_init(|| build_brain(COMPACT_W, COMPACT_H, true))
}

pub(crate) fn morph_dims(m: f32) -> (u16, u16) {
    let idx = ((m.clamp(0.0, 1.0) * MORPH_LAST as f32).round() as usize).min(MORPH_LAST);
    (MORPH_STEPS[idx].0, MORPH_STEPS[idx].1)
}

pub(crate) fn morph_mesh(m: f32) -> &'static BrainMesh {
    let idx = ((m.clamp(0.0, 1.0) * MORPH_LAST as f32).round() as usize).min(MORPH_LAST);
    match idx {
        0 => compact_mesh(),
        MORPH_LAST => hero_mesh(),
        _ => MORPH_MID[idx - 1].get_or_init(|| {
            let (w, h, compact) = MORPH_STEPS[idx];
            build_brain(w, h, compact)
        }),
    }
}

#[inline]
pub(crate) fn sstep(a: f32, b: f32, x: f32) -> f32 {
    let denom = b - a;
    if denom.abs() < 1e-6 {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Deterministic pseudo-random hash in `[0, 1)`.
#[inline]
pub(crate) fn h2(x: f32, y: f32, s: f32) -> f32 {
    let n = (x * 127.1 + y * 311.7 + s * 74.7).sin() * 43_758.547;
    n - n.floor()
}

type Curve = [[f32; 2]; 4];

const MINI_GYRI: [Curve; 3] = [
    [[0.12, 0.16], [0.34, 0.12], [0.46, 0.28], [0.68, 0.24]],
    [[0.14, 0.34], [0.38, 0.29], [0.52, 0.44], [0.78, 0.38]],
    [[0.22, 0.52], [0.44, 0.48], [0.58, 0.60], [0.76, 0.56]],
];

const HERO_GYRI: [Curve; 15] = [
    // Superior frontal gyri: S-hooks curling outward from upper midline toward crown
    [[0.08, 0.11], [0.22, 0.08], [0.32, 0.18], [0.48, 0.13]],
    [[0.09, 0.20], [0.26, 0.16], [0.38, 0.27], [0.58, 0.21]],
    [[0.11, 0.29], [0.28, 0.25], [0.42, 0.36], [0.64, 0.30]],
    // Middle frontal & central sulci: winding diagonal-to-horizontal S-curves
    [[0.12, 0.39], [0.30, 0.34], [0.46, 0.44], [0.72, 0.37]],
    [[0.24, 0.22], [0.36, 0.30], [0.52, 0.26], [0.74, 0.33]],
    [[0.38, 0.14], [0.54, 0.15], [0.66, 0.25], [0.80, 0.27]],
    [[0.16, 0.48], [0.35, 0.43], [0.54, 0.51], [0.82, 0.44]],
    // Lateral (Sylvian) fissure & temporal gyri
    [[0.88, 0.46], [0.70, 0.47], [0.54, 0.41], [0.38, 0.47]],
    [[0.24, 0.54], [0.42, 0.51], [0.58, 0.59], [0.84, 0.54]],
    [[0.36, 0.61], [0.52, 0.57], [0.68, 0.65], [0.84, 0.61]],
    [[0.46, 0.67], [0.60, 0.64], [0.72, 0.69], [0.80, 0.66]],
    // Secondary Y-branches / sulcus forks
    [[0.30, 0.18], [0.34, 0.23], [0.40, 0.23], [0.45, 0.27]],
    [[0.48, 0.35], [0.54, 0.38], [0.60, 0.36], [0.66, 0.40]],
    [[0.58, 0.47], [0.63, 0.52], [0.70, 0.51], [0.76, 0.55]],
    [[0.62, 0.24], [0.68, 0.28], [0.73, 0.26], [0.79, 0.31]],
];

struct RasterCtx<'a> {
    sub_w: usize,
    sub_h: usize,
    cx: f32,
    half: f32,
    typ: &'a [u8],
    dd: &'a [f32],
    ln: &'a mut [u8],
}

fn raster_curve(ctx: &mut RasterCtx<'_>, pts: Curve, tissue_type: u8, min_d: f32) {
    let h_f = ctx.sub_h as f32;
    let mut len = 0.0_f32;
    for k in 0..3 {
        let dx = (pts[k + 1][0] - pts[k][0]) * ctx.half;
        let dy = (pts[k + 1][1] - pts[k][1]) * h_f;
        len += dx.hypot(dy);
    }
    let steps = ((len * 2.2).ceil() as usize).max(12);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let u = 1.0 - t;
        let a = u * u * u;
        let b = 3.0 * u * u * t;
        let c = 3.0 * u * t * t;
        let d = t * t * t;
        let nu = a * pts[0][0] + b * pts[1][0] + c * pts[2][0] + d * pts[3][0];
        let nv = a * pts[0][1] + b * pts[1][1] + c * pts[2][1] + d * pts[3][1];
        let px = (ctx.cx + nu * ctx.half - 0.5).round() as isize;
        let py = (nv * h_f - 0.5).round() as isize;
        if px >= 0 && py >= 0 && (px as usize) < ctx.sub_w && (py as usize) < ctx.sub_h {
            let idx = (py as usize) * ctx.sub_w + (px as usize);
            if ctx.typ[idx] == tissue_type && ctx.dd[idx] > min_d {
                ctx.ln[idx] = 1;
            }
        }
    }
}

#[inline]
fn chamfer_nb(
    typ: &[u8],
    dd: &[f32],
    dims: (usize, usize),
    t: u8,
    pos: (isize, isize),
    off: (isize, isize),
) -> f32 {
    let xx = pos.0 + off.0;
    let yy = pos.1 + off.1;
    if xx < 0 || yy < 0 || xx >= dims.0 as isize || yy >= dims.1 as isize {
        return 0.0;
    }
    let j = (yy as usize) * dims.0 + (xx as usize);
    if typ[j] == t { dd[j] } else { 0.0 }
}

/// Build an anatomical Braille brain mesh of `w` x `rows` terminal cells.
pub(crate) fn build_brain(w: u16, rows: u16, compact: bool) -> BrainMesh {
    let sub_w = usize::from(w) * 2;
    let sub_h = usize::from(rows) * 4;
    let n = sub_w * sub_h;
    let cx = sub_w as f32 / 2.0;
    let h_f = sub_h as f32;
    let half = 0.525 * h_f;

    let mut typ = vec![0_u8; n];
    let mut ln = vec![0_u8; n];
    let mut ol = vec![0_u8; n];
    let mut dd = vec![0.0_f32; n];
    let mut dxp = vec![0.0_f32; n];

    // 1. Unified anatomical silhouette
    for y in 0..sub_h {
        let v = (y as f32 + 0.5) / h_f;
        let fissure_w = if compact {
            0.7
        } else {
            0.9 + 1.8 * sstep(0.10, 0.03, v)
        };
        for x in 0..sub_w {
            let i = y * sub_w + x;
            let dx = x as f32 + 0.5 - cx;
            dxp[i] = dx;
            let au = dx.abs() / half;

            let mut is_cer = false;
            if dx.abs() >= fissure_w && (0.03..=0.73).contains(&v) {
                let mut hw = if v <= 0.42 {
                    let s = (0.42 - v) / 0.39;
                    (1.0 - s.powf(2.05)).max(0.0).sqrt() * (0.91 + 0.06 * sstep(0.06, 0.36, v))
                } else {
                    let s = (v - 0.42) / 0.31;
                    if s < 1.0 {
                        (1.0 - s.powf(2.25)).max(0.0).sqrt() * 0.97
                    } else {
                        0.0
                    }
                };
                let ang = (v - 0.40).atan2(au + 0.01);
                let scallop = if compact {
                    0.0
                } else {
                    0.018 * (ang * 10.0).sin() + 0.010 * (ang * 17.0 + 1.2).sin()
                };
                hw = hw * 0.96 + scallop * sstep(0.15, 0.45, au);
                let vb = 0.54 + 0.19 * sstep(0.05, 0.72, au);
                if au < hw && v < vb {
                    is_cer = true;
                }
            }

            if is_cer {
                typ[i] = Tissue::Cerebrum as u8;
                continue;
            }

            // Brainstem: rounded pons + tapering medulla (priority over cerebellum)
            let mut is_stm = false;
            if (0.53..=0.99).contains(&v) {
                let pons = (-((v - 0.70) / 0.095).powi(2)).exp();
                let medulla_taper = 1.0 - 0.42 * sstep(0.76, 0.99, v);
                let hs = ((if compact { 0.14 } else { 0.115 })
                    + (if compact { 0.06 } else { 0.085 }) * pons)
                    * medulla_taper;
                if au < hs {
                    is_stm = true;
                }
            }
            if is_stm {
                typ[i] = Tissue::Brainstem as u8;
                continue;
            }

            // Cerebellum tucked flush under inferior temporal bases
            if (0.56..=0.87).contains(&v) && dx.abs() >= if compact { 0.8 } else { 1.2 } {
                let u = dx / half;
                let b = (v - 0.725) / 0.125;
                for side in [-1.0_f32, 1.0_f32] {
                    let a = (u - side * 0.41) / 0.38;
                    if a * a + b * b < 1.0 {
                        typ[i] = Tissue::Cerebellum as u8;
                        break;
                    }
                }
            }
        }
    }

    // 2. Chamfer distance-to-edge, per tissue type
    for i in 0..n {
        dd[i] = if typ[i] != 0 { 1e9 } else { 0.0 };
    }
    const R2: f32 = std::f32::consts::SQRT_2;
    for y in 0..sub_h {
        for x in 0..sub_w {
            let i = y * sub_w + x;
            let t = typ[i];
            if t == 0 {
                continue;
            }
            let pos = (x as isize, y as isize);
            let dims = (sub_w, sub_h);
            let d = dd[i]
                .min(chamfer_nb(&typ, &dd, dims, t, pos, (-1, -1)) + R2)
                .min(chamfer_nb(&typ, &dd, dims, t, pos, (0, -1)) + 1.0)
                .min(chamfer_nb(&typ, &dd, dims, t, pos, (1, -1)) + R2)
                .min(chamfer_nb(&typ, &dd, dims, t, pos, (-1, 0)) + 1.0);
            dd[i] = d;
        }
    }
    for y in (0..sub_h).rev() {
        for x in (0..sub_w).rev() {
            let i = y * sub_w + x;
            let t = typ[i];
            if t == 0 {
                continue;
            }
            let pos = (x as isize, y as isize);
            let dims = (sub_w, sub_h);
            let d = dd[i]
                .min(chamfer_nb(&typ, &dd, dims, t, pos, (1, 1)) + R2)
                .min(chamfer_nb(&typ, &dd, dims, t, pos, (0, 1)) + 1.0)
                .min(chamfer_nb(&typ, &dd, dims, t, pos, (-1, 1)) + R2)
                .min(chamfer_nb(&typ, &dd, dims, t, pos, (1, 0)) + 1.0);
            dd[i] = d;
        }
    }
    let mut dm = [1.0_f32; 4];
    for i in 0..n {
        let t = typ[i] as usize;
        if t != 0 && dd[i] > dm[t] {
            dm[t] = dd[i];
        }
    }

    // 3. Crisp outlines
    for i in 0..n {
        if typ[i] != 0 && dd[i] < 1.08 {
            ol[i] = 1;
        }
    }

    // 4. Explicit anatomical cubic Bezier gyri/sulci curves
    {
        let mut rctx = RasterCtx {
            sub_w,
            sub_h,
            cx,
            half,
            typ: &typ,
            dd: &dd,
            ln: &mut ln,
        };
        if compact {
            for side in [-1.0_f32, 1.0_f32] {
                for curve in MINI_GYRI {
                    let mapped = curve.map(|p| [side * p[0], p[1]]);
                    raster_curve(&mut rctx, mapped, Tissue::Cerebrum as u8, 0.9);
                }
            }
        } else {
            for side in [-1.0_f32, 1.0_f32] {
                for (idx, curve) in HERO_GYRI.iter().enumerate() {
                    let j = if side > 0.0 {
                        (h2(idx as f32, 1.0, 7.0) - 0.5) * 0.022
                    } else {
                        0.0
                    };
                    let mut mapped = *curve;
                    for (k, pt) in mapped.iter_mut().enumerate() {
                        let shift = if k == 1 || k == 2 { j } else { 0.0 };
                        pt[0] = side * (pt[0] + shift);
                        pt[1] += shift * 0.7;
                    }
                    raster_curve(&mut rctx, mapped, Tissue::Cerebrum as u8, 1.3);
                }
            }

            // Cerebellum folia: 5 parallel horizontal arcs
            for side in [-1.0_f32, 1.0_f32] {
                for f in 0..5 {
                    let v0 = 0.64 + f as f32 * 0.044;
                    let folia = [
                        [side * 0.18, v0 - 0.01],
                        [side * 0.34, v0 + 0.015],
                        [side * 0.54, v0 + 0.015],
                        [side * 0.70, v0 - 0.015],
                    ];
                    raster_curve(&mut rctx, folia, Tissue::Cerebellum as u8, 1.1);
                }
            }

            // Brainstem: 2 pontine curves + 2 medulla fiber lines
            raster_curve(
                &mut rctx,
                [[-0.12, 0.67], [-0.04, 0.685], [0.04, 0.685], [0.12, 0.67]],
                Tissue::Brainstem as u8,
                1.0,
            );
            raster_curve(
                &mut rctx,
                [[-0.13, 0.72], [-0.04, 0.735], [0.04, 0.735], [0.13, 0.72]],
                Tissue::Brainstem as u8,
                1.0,
            );
            raster_curve(
                &mut rctx,
                [[-0.045, 0.76], [-0.04, 0.83], [-0.035, 0.90], [-0.03, 0.96]],
                Tissue::Brainstem as u8,
                1.0,
            );
            raster_curve(
                &mut rctx,
                [[0.045, 0.76], [0.04, 0.83], [0.035, 0.90], [0.03, 0.96]],
                Tissue::Brainstem as u8,
                1.0,
            );
        }
    }

    // 5. Per-cell statistics for soft dome-shaded cell fill
    let cell_n = usize::from(w) * usize::from(rows);
    let mut c_typ = vec![0_u8; cell_n];
    let mut c_cov = vec![0.0_f32; cell_n];
    let mut c_dn = vec![0.0_f32; cell_n];
    let mut c_au = vec![0.0_f32; cell_n];
    let mut c_xs = vec![0.0_f32; cell_n];
    let mut c_v = vec![0.0_f32; cell_n];
    let mut filled_cells = Vec::new();

    for r in 0..usize::from(rows) {
        for c in 0..usize::from(w) {
            let k = r * usize::from(w) + c;
            let mut cnt = [0_u32; 4];
            let mut sd = [0.0_f32; 4];
            let mut au = 0.0_f32;
            let mut xs = 0.0_f32;
            let mut tot = 0_u32;

            for yy in 0..4 {
                for xx in 0..2 {
                    let i = (r * 4 + yy) * sub_w + c * 2 + xx;
                    let t = typ[i] as usize;
                    if t == 0 {
                        continue;
                    }
                    cnt[t] += 1;
                    sd[t] += dd[i] / dm[t];
                    au += dxp[i].abs() / half;
                    xs += dxp[i] / half;
                    tot += 1;
                }
            }
            if tot == 0 {
                continue;
            }
            let mut bt = 1_usize;
            for t in 2..=3 {
                if cnt[t] > cnt[bt] {
                    bt = t;
                }
            }
            c_typ[k] = bt as u8;
            c_cov[k] = tot as f32 / 8.0;
            c_dn[k] = if cnt[bt] > 0 {
                sd[bt] / cnt[bt] as f32
            } else {
                0.0
            };
            c_au[k] = au / tot as f32;
            c_xs[k] = xs / tot as f32;
            c_v[k] = (r * 4 + 2) as f32 / h_f;
            filled_cells.push(k);
        }
    }

    // 6. Pre-indexed active Braille sub-pixels
    let mut dots = Vec::new();
    for y in 0..sub_h {
        let v = (y as f32 + 0.5) / h_f;
        for x in 0..sub_w {
            let i = y * sub_w + x;
            let tissue = Tissue::from_u8(typ[i]);
            if tissue == Tissue::Empty || (ol[i] == 0 && ln[i] == 0) {
                continue;
            }
            let dx = dxp[i];
            dots.push(BrainDot {
                x: x as u16,
                y: y as u16,
                tissue,
                is_outline: ol[i] != 0,
                dx,
                au: dx.abs() / half,
                v,
            });
        }
    }

    BrainMesh {
        w,
        rows,
        c_typ,
        c_cov,
        c_dn,
        c_au,
        c_xs,
        c_v,
        filled_cells,
        dots,
    }
}
