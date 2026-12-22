//! Brain renderer INTERFACE (frozen).
//!
//! Contract for [`BrainWidget`]:
//! - It receives the FULL stage `Rect` (everything between the top chrome or
//!   prompt strip and the chat box).
//! - It draws the brain centred, the axons fanning below it, and a soft radial
//!   background glow across the whole stage.
//! - It owns the idle wordmark when `show_wordmark` is set, and the spark gist
//!   tag 2 rows above the crown.
//! - It draws at most 5 axons and summarises the rest with a "+N" stem badge.
//! - It must never panic on any `Rect` size, including 0x0.
//! - The app draws the wing text AFTER the brain and sets only the foreground
//!   (never the background), so the glow shows through.

mod axons;
mod geometry;
mod render;

use crate::theme::ColorTier;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

/// Full hero brain or the small header version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrainMode {
    Hero,
    Compact,
}

/// Quota pool a limb draws from (decides its colour).
///
/// Serialised as `claude`, `gemini`, `agy_claude` for the telemetry event bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pool {
    Claude,
    Gemini,
    AgyClaude,
}

/// Direction of a midline spark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SparkDir {
    LeftToRight,
    RightToLeft,
}

/// A message crossing the corpus callosum.
#[derive(Clone, Debug, PartialEq)]
pub struct Spark {
    pub dir: SparkDir,
    pub progress: f32,
    pub gist: Option<String>,
}

/// A helper agent drawn as a nerve branch.
#[derive(Clone, Debug, PartialEq)]
pub struct Limb {
    pub pool: Pool,
    pub model: String,
    pub job: String,
    pub elapsed_secs: f32,
    pub progress: f32,
    pub done: bool,
    pub featured: bool,
}

/// Terminal capabilities the renderer must respect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderCaps {
    pub color: ColorTier,
    pub ascii_only: bool,
}

/// Everything the renderer needs for one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct BrainState {
    pub mode: BrainMode,
    pub t: f32,
    pub left_activity: f32,
    pub right_activity: f32,
    pub spark: Option<Spark>,
    pub limbs: Vec<Limb>,
    pub show_wordmark: bool,
    pub stand_in: bool,
    pub tension: f32,
    /// `Some(m)` (0 < m < 1, 0 = compact, 1 = hero) during a Hero/Compact morph.
    pub morph: Option<f32>,
    /// Wake ripple progress after Enter (0 when idle, 0..1 while it runs).
    pub wake_pulse: f32,
    pub caps: RenderCaps,
}

/// Where the renderer puts things inside a stage `Rect` (absolute coordinates).
///
/// Use [`layout`] instead of re-deriving positions, so the app's wing text and
/// the brain can never disagree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrainLayout {
    /// The brain mesh itself (zero-sized when it does not fit).
    pub brain: Rect,
    /// The band below the brain used by the axon fan (zero-height without limbs).
    pub axons: Rect,
    /// Row where the first wing line belongs: the lower-middle of the brain.
    pub wing_row: u16,
    /// Wordmark/gist rows above, brain and axons below: the whole block that
    /// the renderer centres vertically in the area.
    pub block: Rect,
}

/// Compute the brain placement the renderer will use for `area` and `state`.
pub fn layout(area: Rect, state: &BrainState) -> BrainLayout {
    render::plan_layout(state, area)
}

/// Widget wrapper; see the module docs for the contract.
#[derive(Clone, Copy, Debug)]
pub struct BrainWidget<'a> {
    pub state: &'a BrainState,
}

impl Widget for BrainWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        render::render_brain(self.state, area, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    fn sample_state(mode: BrainMode) -> BrainState {
        BrainState {
            mode,
            t: 1.25,
            left_activity: 0.7,
            right_activity: 0.8,
            spark: Some(Spark {
                dir: SparkDir::RightToLeft,
                progress: 0.45,
                gist: Some("hooks, not scraping".to_string()),
            }),
            limbs: vec![
                Limb {
                    pool: Pool::Claude,
                    model: "haiku".to_string(),
                    job: "scan".to_string(),
                    elapsed_secs: 1.2,
                    progress: 0.6,
                    done: false,
                    featured: false,
                },
                Limb {
                    pool: Pool::AgyClaude,
                    model: "sonnet-5.6".to_string(),
                    job: "cell shader".to_string(),
                    elapsed_secs: 3.8,
                    progress: 0.7,
                    done: false,
                    featured: true,
                },
                Limb {
                    pool: Pool::Gemini,
                    model: "flash-lite".to_string(),
                    job: "verify".to_string(),
                    elapsed_secs: 0.9,
                    progress: 1.0,
                    done: true,
                    featured: false,
                },
            ],
            show_wordmark: false,
            stand_in: false,
            tension: 0.0,
            morph: None,
            wake_pulse: 0.0,
            caps: RenderCaps {
                color: ColorTier::TrueColor,
                ascii_only: false,
            },
        }
    }

    fn render_buf(state: &BrainState, w: u16, h: u16) -> Buffer {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        BrainWidget { state }.render(area, &mut buf);
        buf
    }

    fn buf_text(buf: &Buffer) -> String {
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                if let Some(c) = buf.cell((x, y)) {
                    out.push_str(c.symbol());
                }
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn deterministic_at_same_t() {
        let st = sample_state(BrainMode::Hero);
        let b1 = render_buf(&st, 140, 40);
        let b2 = render_buf(&st, 140, 40);
        assert_eq!(b1, b2);
    }

    #[test]
    fn hero_renders_braille_gyri() {
        let st = sample_state(BrainMode::Hero);
        let buf = render_buf(&st, 140, 40);
        let text = buf_text(&buf);
        let braille_count = text
            .chars()
            .filter(|&c| ('\u{2800}'..='\u{28FF}').contains(&c))
            .count();
        assert!(
            braille_count > 100,
            "expected Braille gyri, got {braille_count}"
        );
        assert!(text.contains("hooks, not scraping"));
        assert!(text.contains("sonnet-5.6 · cell shader (3.8s)"));
    }

    #[test]
    fn compact_renders_braille_glyphs() {
        let mut st = sample_state(BrainMode::Compact);
        st.limbs.clear();
        st.spark = None;
        let buf = render_buf(&st, 140, 5);
        let text = buf_text(&buf);
        let braille_count = text
            .chars()
            .filter(|&c| ('\u{2800}'..='\u{28FF}').contains(&c))
            .count();
        assert!(
            braille_count > 15,
            "expected compact Braille, got {braille_count}"
        );
    }

    #[test]
    fn tiny_and_degenerate_rects_never_panic() {
        let st = sample_state(BrainMode::Hero);
        for (w, h) in [(0, 0), (1, 1), (10, 3), (40, 12)] {
            let _ = render_buf(&st, w, h);
        }
    }

    #[test]
    fn more_than_five_limbs_shows_badge_and_caps_at_five() {
        let mut st = sample_state(BrainMode::Hero);
        st.limbs = (0..7)
            .map(|i| Limb {
                pool: Pool::Claude,
                model: format!("m{i}"),
                job: "work".to_string(),
                elapsed_secs: 1.0,
                progress: 0.5,
                done: false,
                featured: false,
            })
            .collect();
        let buf = render_buf(&st, 140, 40);
        let text = buf_text(&buf);
        assert!(text.contains("+2"), "expected +2 badge:\n{text}");
        assert!(text.contains("m4"));
        assert!(!text.contains("m5"));
        assert!(!text.contains("m6"));
    }

    #[test]
    fn stand_in_shifts_right_hemisphere_color() {
        let mut normal = sample_state(BrainMode::Hero);
        normal.limbs.clear();
        normal.spark = None;
        let mut stand_in = normal.clone();
        stand_in.stand_in = true;

        let b_norm = render_buf(&normal, 140, 40);
        let b_si = render_buf(&stand_in, 140, 40);

        let right_fg = |b: &Buffer| -> Vec<Color> {
            (0..b.area.height)
                .flat_map(|y| (75..100).filter_map(move |x| b.cell((x, y)).map(|c| c.fg)))
                .collect()
        };
        assert_ne!(right_fg(&b_norm), right_fg(&b_si));
    }

    #[test]
    fn all_color_tiers_and_ascii_only() {
        let tiers = [
            ColorTier::TrueColor,
            ColorTier::Color256,
            ColorTier::Ansi16,
            ColorTier::NoColor,
        ];
        for tier in tiers {
            let mut st = sample_state(BrainMode::Hero);
            st.spark = None;
            st.show_wordmark = true;
            st.caps = RenderCaps {
                color: tier,
                ascii_only: false,
            };
            let buf = render_buf(&st, 140, 40);
            assert!(buf_text(&buf).contains("█▀▀▀▄"));
            if tier != ColorTier::TrueColor {
                for y in 0..buf.area.height {
                    for x in 0..buf.area.width {
                        if let Some(c) = buf.cell((x, y)) {
                            assert_eq!(c.bg, Color::Reset, "non-TrueColor must not tint bg");
                        }
                    }
                }
            }

            st.caps.ascii_only = true;
            let ascii_buf = render_buf(&st, 140, 40);
            let ascii_text = buf_text(&ascii_buf);
            assert!(ascii_text.contains("Big Brain"));
            assert!(
                ascii_text.is_ascii(),
                "ascii_only emitted non-ASCII:\n{ascii_text}"
            );
        }
    }

    #[test]
    fn stage_glow_fades_cleanly_at_top_and_bottom_edges() {
        let mut idle = sample_state(BrainMode::Hero);
        idle.limbs.clear();
        idle.spark = None;
        idle.show_wordmark = true;
        idle.left_activity = 0.25;
        idle.right_activity = 0.25;

        let thinking = sample_state(BrainMode::Hero);

        for (name, st) in [("idle", &idle), ("thinking", &thinking)] {
            for (w, h) in [(140_u16, 30_u16), (200, 50)] {
                let buf = render_buf(st, w, h);
                for y in [0, h - 1] {
                    for x in 0..w {
                        let cell = buf.cell((x, y)).expect("cell in bounds");
                        assert_eq!(
                            cell.bg,
                            crate::theme::BG,
                            "{name} {w}x{h}: non-BG bg at ({x}, {y})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn stage_has_no_side_edge_strips() {
        let mut idle = sample_state(BrainMode::Hero);
        idle.limbs.clear();
        idle.spark = None;
        idle.left_activity = 0.25;
        idle.right_activity = 0.25;
        let thinking = sample_state(BrainMode::Hero);
        for (name, st) in [("idle", &idle), ("thinking", &thinking)] {
            let buf = render_buf(st, 140, 40);
            for y in 0..40_u16 {
                for x in [0_u16, 139] {
                    let cell = buf.cell((x, y)).expect("cell in bounds");
                    assert!(
                        cell.bg == crate::theme::BG || cell.bg == Color::Reset,
                        "{name}: edge strip at ({x}, {y}): {:?}",
                        cell.bg
                    );
                }
            }
        }
    }

    #[test]
    fn idle_wordmark_large_and_fallback() {
        let mut st = sample_state(BrainMode::Hero);
        st.limbs.clear();
        st.spark = None;
        st.show_wordmark = true;

        let large = buf_text(&render_buf(&st, 140, 30));
        assert!(large.contains("█▀▀▀▄"), "expected large wordmark:\n{large}");

        let narrow = buf_text(&render_buf(&st, 40, 20));
        assert!(
            narrow.contains("Big Brain"),
            "expected narrow fallback wordmark:\n{narrow}"
        );

        st.caps.ascii_only = true;
        let ascii = buf_text(&render_buf(&st, 140, 30));
        assert!(
            ascii.contains("Big Brain"),
            "expected ascii fallback wordmark:\n{ascii}"
        );
    }

    fn rgb_lum(c: Color) -> f32 {
        match c {
            Color::Rgb(r, g, b) => 0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b),
            _ => 0.0,
        }
    }

    fn hemisphere_lum(buf: &Buffer, rect: Rect) -> (f32, f32) {
        let mid = rect.x + rect.width / 2;
        let mut left = 0.0_f32;
        let mut right = 0.0_f32;
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                if let Some(cell) = buf.cell((x, y)) {
                    let l = rgb_lum(cell.fg) + rgb_lum(cell.bg);
                    if x < mid.saturating_sub(1) {
                        left += l;
                    } else if x > mid + 1 {
                        right += l;
                    }
                }
            }
        }
        (left, right)
    }

    fn braille_dot_count(buf: &Buffer, rect: Rect) -> u32 {
        let mut count = 0_u32;
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                if let Some(cell) = buf.cell((x, y))
                    && let Some(ch) = cell.symbol().chars().next()
                    && ('\u{2801}'..='\u{28FF}').contains(&ch)
                {
                    count += (ch as u32 & 0xFF).count_ones();
                }
            }
        }
        count
    }

    #[test]
    fn per_hemisphere_activity_is_independent() {
        let mut base = sample_state(BrainMode::Hero);
        base.limbs.clear();
        base.spark = None;

        let mut left_hot = base.clone();
        left_hot.left_activity = 0.95;
        left_hot.right_activity = 0.05;

        let mut right_hot = base;
        right_hot.left_activity = 0.05;
        right_hot.right_activity = 0.95;

        let area = Rect::new(0, 0, 140, 40);
        let brain_rect = layout(area, &left_hot).brain;

        let (l_a, r_a) = hemisphere_lum(&render_buf(&left_hot, 140, 40), brain_rect);
        let (l_b, r_b) = hemisphere_lum(&render_buf(&right_hot, 140, 40), brain_rect);

        assert!(
            l_a > r_a,
            "expected left > right when left=0.95: {l_a} vs {r_a}"
        );
        assert!(
            r_b > l_b,
            "expected right > left when right=0.95: {r_b} vs {l_b}"
        );
        assert!(
            l_a > l_b,
            "expected left(0.95) > left(0.05): {l_a} vs {l_b}"
        );
        assert!(
            r_b > r_a,
            "expected right(0.95) > right(0.05): {r_b} vs {r_a}"
        );
    }

    #[test]
    fn limb_growth_return_pulse_and_retraction() {
        let mut st = sample_state(BrainMode::Hero);
        st.spark = None;
        st.limbs = vec![Limb {
            pool: Pool::Gemini,
            model: "flash-lite".to_string(),
            job: "verify".to_string(),
            elapsed_secs: 1.0,
            progress: 0.1,
            done: false,
            featured: false,
        }];

        let area = Rect::new(0, 0, 140, 40);
        let axons_rect = layout(area, &st).axons;

        let buf_early = render_buf(&st, 140, 40);
        let dots_early = braille_dot_count(&buf_early, axons_rect);

        st.limbs[0].progress = 1.0;
        let buf_grown = render_buf(&st, 140, 40);
        let dots_grown = braille_dot_count(&buf_grown, axons_rect);
        assert!(
            dots_grown > dots_early,
            "expected axon to grow more Braille dots: {dots_grown} vs {dots_early}"
        );

        st.limbs[0].done = true;
        st.limbs[0].progress = 0.2;
        let buf_ret = render_buf(&st, 140, 40);
        let text_ret = buf_text(&buf_ret);
        let dots_ret = braille_dot_count(&buf_ret, axons_rect);
        assert!(text_ret.contains("✦"), "expected return star:\n{text_ret}");
        assert!(text_ret.contains("✓"), "expected checkmark:\n{text_ret}");
        assert!(
            text_ret.contains("flash-lite"),
            "expected label during return pulse:\n{text_ret}"
        );

        st.limbs[0].progress = 0.92;
        let buf_retract = render_buf(&st, 140, 40);
        let text_retract = buf_text(&buf_retract);
        let dots_retract = braille_dot_count(&buf_retract, axons_rect);
        assert!(
            dots_retract < dots_ret,
            "expected fewer Braille dots after retraction: {dots_retract} vs {dots_ret}"
        );
        assert!(
            !text_retract.contains("flash-lite"),
            "expected label faded out at 0.92:\n{text_retract}"
        );
    }

    #[test]
    fn directional_spark_tags_unicode_and_ascii() {
        for (ascii_only, ltr_tag, rtl_tag) in [
            (
                false,
                "Opus → Neon · sync check",
                "Neon → Opus · sync check",
            ),
            (
                true,
                "Opus -> Neon . sync check",
                "Neon -> Opus . sync check",
            ),
        ] {
            for (dir, expected) in [
                (SparkDir::LeftToRight, ltr_tag),
                (SparkDir::RightToLeft, rtl_tag),
            ] {
                let mut st = sample_state(BrainMode::Hero);
                st.caps.ascii_only = ascii_only;
                st.spark = Some(Spark {
                    dir,
                    progress: 0.5,
                    gist: Some("sync check".to_string()),
                });
                let text = buf_text(&render_buf(&st, 140, 40));
                assert!(text.contains(expected), "missing {expected:?}:\n{text}");
            }
        }
    }

    #[test]
    fn tension_shimmer_shifts_midline_colors_hero_and_compact() {
        let midline_colors = |b: &Buffer, rect: Rect| -> Vec<(Color, Color)> {
            let mid = rect.x + rect.width / 2;
            let x0 = mid.saturating_sub(3).max(rect.x);
            let x1 = (mid + 3).min(rect.right().saturating_sub(1));
            (rect.y..rect.bottom())
                .flat_map(|y| (x0..=x1).filter_map(move |x| b.cell((x, y)).map(|c| (c.fg, c.bg))))
                .collect()
        };

        // Hero: tension=0.85 shifts midline fissure pixels relative to tension=0.0
        let mut hero0 = sample_state(BrainMode::Hero);
        hero0.limbs.clear();
        hero0.spark = None;
        hero0.tension = 0.0;
        let mut hero85 = hero0.clone();
        hero85.tension = 0.85;
        let hero_rect = layout(Rect::new(0, 0, 140, 40), &hero0).brain;
        assert_ne!(
            midline_colors(&render_buf(&hero0, 140, 40), hero_rect),
            midline_colors(&render_buf(&hero85, 140, 40), hero_rect),
            "expected Hero tension=0.85 to shift midline colors"
        );

        // Compact: tension=0.35 and 0.65 shift midline fissure pixels relative to 0.0
        let mut comp0 = sample_state(BrainMode::Compact);
        comp0.limbs.clear();
        comp0.spark = None;
        comp0.tension = 0.0;
        let comp_rect = layout(Rect::new(0, 0, 140, 5), &comp0).brain;
        let base_comp = midline_colors(&render_buf(&comp0, 140, 5), comp_rect);
        for t in [0.35_f32, 0.65_f32] {
            let mut comp_t = comp0.clone();
            comp_t.tension = t;
            assert_ne!(
                base_comp,
                midline_colors(&render_buf(&comp_t, 140, 5), comp_rect),
                "expected Compact tension={t} to shift midline colors"
            );
        }

        // ASCII mode: tension > 0.05 changes midline column styling and spark glyphs
        let mut ascii0 = hero0;
        ascii0.caps.ascii_only = true;
        let mut ascii85 = ascii0.clone();
        ascii85.tension = 0.85;
        let b0 = render_buf(&ascii0, 140, 40);
        let b85 = render_buf(&ascii85, 140, 40);
        let ascii_rect = layout(Rect::new(0, 0, 140, 40), &ascii0).brain;
        let mid_x = ascii_rect.x + ascii_rect.width / 2;
        let col0: Vec<(String, Color)> = (ascii_rect.y..ascii_rect.bottom())
            .filter_map(|y| b0.cell((mid_x, y)).map(|c| (c.symbol().to_string(), c.fg)))
            .collect();
        let col85: Vec<(String, Color)> = (ascii_rect.y..ascii_rect.bottom())
            .filter_map(|y| b85.cell((mid_x, y)).map(|c| (c.symbol().to_string(), c.fg)))
            .collect();
        assert_ne!(col0, col85, "expected ASCII midline styling to change");
        assert!(
            col85.iter().any(|(sym, _)| sym == "!"),
            "expected '!' spark glyph on ASCII midline under tension"
        );
    }

    #[test]
    fn morph_ladder_scales_monotonically_from_compact_to_hero() {
        let area = Rect::new(0, 0, 140, 40);
        let mut compact_st = sample_state(BrainMode::Compact);
        compact_st.limbs.clear();
        compact_st.spark = None;
        let mut hero_st = sample_state(BrainMode::Hero);
        hero_st.limbs.clear();
        hero_st.spark = None;

        let compact_lay = layout(area, &compact_st);
        let hero_lay = layout(area, &hero_st);

        let mut prev_w = 0_u16;
        let mut prev_h = 0_u16;
        for (idx, m) in [0.0_f32, 0.25, 0.5, 0.75, 1.0].into_iter().enumerate() {
            let mut st = hero_st.clone();
            st.morph = Some(m);
            let lay = layout(area, &st);
            let _ = render_buf(&st, 140, 40);
            assert!(lay.brain.width > 0 && lay.brain.height > 0);
            assert!(
                lay.brain.width >= prev_w && lay.brain.height >= prev_h,
                "morph {m} shrank: {:?} after ({prev_w}, {prev_h})",
                lay.brain
            );
            prev_w = lay.brain.width;
            prev_h = lay.brain.height;
            if idx == 0 {
                assert_eq!(lay.brain, compact_lay.brain);
            } else if idx == 4 {
                assert_eq!(lay.brain, hero_lay.brain);
            }
        }
    }

    #[test]
    fn wake_pulse_illuminates_brain_bottom_to_top() {
        let area = Rect::new(0, 0, 140, 40);
        let mut base = sample_state(BrainMode::Hero);
        base.limbs.clear();
        base.spark = None;
        base.wake_pulse = 0.0;

        let brain_rect = layout(area, &base).brain;
        let region_colors = |b: &Buffer, y0: u16, y1: u16| -> Vec<(Color, Color)> {
            (y0..y1)
                .flat_map(|y| {
                    (brain_rect.x..brain_rect.right())
                        .filter_map(move |x| b.cell((x, y)).map(|c| (c.fg, c.bg)))
                })
                .collect()
        };

        let mut low_pulse = base.clone();
        low_pulse.wake_pulse = 0.15;
        let mut high_pulse = base.clone();
        high_pulse.wake_pulse = 0.80;

        let b_base = render_buf(&base, 140, 40);
        let b_low = render_buf(&low_pulse, 140, 40);
        let b_high = render_buf(&high_pulse, 140, 40);

        let lower_y0 = brain_rect.y + brain_rect.height * 3 / 4;
        let lower_y1 = brain_rect.bottom();
        assert_ne!(
            region_colors(&b_base, lower_y0, lower_y1),
            region_colors(&b_low, lower_y0, lower_y1),
            "expected wake_pulse=0.15 to illuminate lower brainstem/lobes"
        );

        let upper_y0 = brain_rect.y;
        let upper_y1 = brain_rect.y + brain_rect.height / 3;
        assert_ne!(
            region_colors(&b_base, upper_y0, upper_y1),
            region_colors(&b_high, upper_y0, upper_y1),
            "expected wake_pulse=0.80 to illuminate upper crown"
        );
    }

    #[test]
    fn compact_halo_has_no_solid_edge_boxes() {
        // The 18x5 compact brain's thin edge cells (1-2 dots) must fade into the
        // stage glow, not stand out as solid plum/slate boxes.
        let mut st = sample_state(BrainMode::Compact);
        st.limbs.clear();
        st.spark = None;
        st.left_activity = 0.15;
        st.right_activity = 0.15;
        for area in [Rect::new(0, 0, 60, 7), Rect::new(0, 0, 60, 5)] {
            let buf = render_buf(&st, area.width, area.height);
            let lay = layout(area, &st);
            let r = lay.brain;
            assert_eq!((r.width, r.height), (18, 5));
            let mesh = geometry::compact_mesh();
            let w = usize::from(mesh.w);
            let mut checked = 0;
            for k in 0..mesh.c_cov.len() {
                if mesh.c_typ[k] == 0 || mesh.c_cov[k] > 0.4 {
                    continue;
                }
                let (c, rr) = ((k % w) as u16, (k / w) as u16);
                let (x, y) = (r.x + c, r.y + rr);
                // Nearest empty cell on the same row is the halo reference.
                let Some(nx) = (1..6_i32)
                    .flat_map(|d| [-d, d])
                    .map(|d| i32::from(c) + d)
                    .find(|&cc| {
                        (0..w as i32).contains(&cc)
                            && mesh.c_typ[usize::from(rr) * w + cc as usize] == 0
                    })
                    .map(|cc| r.x + cc as u16)
                else {
                    continue;
                };
                let d = rgb_lum(buf[(x, y)].bg) - rgb_lum(buf[(nx, y)].bg);
                assert!(d < 6.0, "solid box at {c},{rr} in {area:?}: step {d}");
                checked += 1;
            }
            assert!(checked > 0);
        }
    }

    #[test]
    fn morph_ladder_has_13_cached_steps() {
        assert_eq!(geometry::MORPH_STEPS.len(), 13);
        assert_eq!(geometry::morph_dims(0.0), (18, 5));
        assert_eq!(geometry::morph_dims(1.0), (44, 20));
        let mut prev = (0, 0);
        for i in 0..=100 {
            let d = geometry::morph_dims(i as f32 / 100.0);
            assert!(d.0 >= prev.0 && d.1 >= prev.1);
            prev = d;
            let m = geometry::morph_mesh(i as f32 / 100.0);
            assert_eq!((m.w, m.rows), d);
        }
    }

    #[test]
    fn small_widths_and_tiny_sizes_never_panic_with_particles_and_spark() {
        for mode in [BrainMode::Hero, BrainMode::Compact] {
            let st = sample_state(mode);
            for (w, h) in [(0, 0), (1, 1), (9, 3), (10, 4), (20, 5), (30, 9)] {
                let _ = render_buf(&st, w, h);
            }
        }
    }
}
