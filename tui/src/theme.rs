//! Palette tokens (VISUAL.md section 3) and colour-tier mapping.

use ratatui::style::Color;

macro_rules! tokens {
    ($($(#[$m:meta])* $name:ident = $r:expr, $g:expr, $b:expr;)*) => {
        $($(#[$m])* pub const $name: Color = Color::Rgb($r, $g, $b);)*
    };
}

tokens! {
    // Surfaces
    /// Primary obsidian canvas.
    BG = 11, 10, 16;
    /// Herdr-style top window bar.
    CHROME_BAR = 17, 16, 24;
    /// Input box and container fill.
    FILL = 18, 16, 26;
    /// Prompt strip, user bubble, footer card.
    CARD = 22, 20, 34;
    /// Default borders and dividers.
    BORDER = 43, 39, 56;
    /// Unlit brain tissue.
    PLUM = 25, 20, 33;
    /// Midtone brain tissue.
    PLUM2 = 32, 26, 42;
    /// Midline fissure shadow.
    FISS = 7, 6, 11;
    // Text tiers
    /// Primary body text.
    TEXT = 230, 222, 234;
    /// High-emphasis headings.
    BONE = 236, 228, 238;
    /// Footer keybind labels.
    KEY = 122, 116, 144;
    /// Placeholders and secondary labels.
    MUTED = 92, 86, 110;
    /// Footer descriptions and separators.
    FAINT = 77, 71, 92;
    // Claude (left / Opus)
    CLAUDE = 224, 122, 95;
    CLAUDE_HI = 244, 163, 130;
    CLAUDE_DEEP = 74, 36, 28;
    CLAUDE_WORD = 240, 147, 114;
    // Gemini (right / Neon)
    GEMINI = 108, 180, 238;
    GEMINI_HI = 156, 212, 255;
    GEMINI_DEEP = 26, 51, 75;
    GEMINI_WORD = 126, 196, 250;
    // Third pool and semantic
    /// Third pool (limbs / sync).
    IRIS = 180, 160, 229;
    /// Muted amber-slate for the Neon wing while a Claude stand-in covers.
    AMBER_SLATE = 176, 154, 112;
    /// Warning / disagreement spark.
    WARNING = 244, 200, 110;
    /// Approve button.
    MINT = 126, 214, 164;
    /// Deny button.
    CORAL = 232, 112, 112;
}

/// How many colours the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorTier {
    TrueColor,
    Color256,
    Ansi16,
    NoColor,
}

impl ColorTier {
    /// Detect from the process environment (`NO_COLOR`, `COLORTERM`, `TERM`).
    pub fn detect() -> Self {
        let get = |k: &str| std::env::var(k).ok();
        Self::detect_from(
            get("NO_COLOR").as_deref(),
            get("COLORTERM").as_deref(),
            get("TERM").as_deref(),
        )
    }

    /// Pure detection, for tests.
    pub fn detect_from(
        no_color: Option<&str>,
        colorterm: Option<&str>,
        term: Option<&str>,
    ) -> Self {
        if no_color.is_some_and(|v| !v.is_empty()) {
            return Self::NoColor;
        }
        if colorterm.is_some_and(|v| {
            let v = v.to_ascii_lowercase();
            v.contains("truecolor") || v.contains("24bit")
        }) {
            return Self::TrueColor;
        }
        match term {
            Some("dumb") => Self::NoColor,
            Some(t) if t.contains("256color") => Self::Color256,
            _ => Self::Ansi16,
        }
    }
}

const ANSI16: [(Color, (u8, u8, u8)); 16] = [
    (Color::Black, (0, 0, 0)),
    (Color::Red, (205, 49, 49)),
    (Color::Green, (13, 188, 121)),
    (Color::Yellow, (229, 229, 16)),
    (Color::Blue, (36, 114, 200)),
    (Color::Magenta, (188, 63, 188)),
    (Color::Cyan, (17, 168, 205)),
    (Color::Gray, (229, 229, 229)),
    (Color::DarkGray, (102, 102, 102)),
    (Color::LightRed, (241, 76, 76)),
    (Color::LightGreen, (35, 209, 139)),
    (Color::LightYellow, (245, 245, 67)),
    (Color::LightBlue, (59, 142, 234)),
    (Color::LightMagenta, (214, 112, 214)),
    (Color::LightCyan, (41, 184, 219)),
    (Color::White, (255, 255, 255)),
];

fn dist(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let d = |x: u8, y: u8| (i32::from(x) - i32::from(y)).pow(2) as u32;
    d(a.0, b.0) + d(a.1, b.1) + d(a.2, b.2)
}

fn to_256(r: u8, g: u8, b: u8) -> u8 {
    if r.abs_diff(g) < 8 && g.abs_diff(b) < 8 && (8..=238).contains(&r) {
        return 232 + ((u16::from(r) - 8) * 24 / 231).min(23) as u8;
    }
    let lv = |v: u8| ((u16::from(v) * 5 + 127) / 255) as u8;
    16 + 36 * lv(r) + 6 * lv(g) + lv(b)
}

/// Map a truecolor to the nearest colour the active tier can show.
pub fn map(tier: ColorTier, c: Color) -> Color {
    match (tier, c) {
        (ColorTier::NoColor, _) => Color::Reset,
        (ColorTier::TrueColor, c) => c,
        (ColorTier::Color256, Color::Rgb(r, g, b)) => Color::Indexed(to_256(r, g, b)),
        (ColorTier::Ansi16, Color::Rgb(r, g, b)) => ANSI16
            .iter()
            .min_by_key(|(_, rgb)| dist(*rgb, (r, g, b)))
            .map_or(Color::Reset, |(c, _)| *c),
        (_, c) => c,
    }
}

/// Linear blend of two RGB colours (`t` clamped to 0..=1). Non-RGB returns `a`.
pub fn lerp(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(ar, ag, ab), Color::Rgb(br, bg, bb)) => {
            let t = if t.is_finite() {
                t.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
            Color::Rgb(m(ar, br), m(ag, bg), m(ab, bb))
        }
        _ => a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection() {
        assert_eq!(
            ColorTier::detect_from(Some("1"), Some("truecolor"), None),
            ColorTier::NoColor
        );
        assert_eq!(
            ColorTier::detect_from(None, Some("truecolor"), None),
            ColorTier::TrueColor
        );
        assert_eq!(
            ColorTier::detect_from(None, None, Some("xterm-256color")),
            ColorTier::Color256
        );
        assert_eq!(
            ColorTier::detect_from(None, None, Some("xterm")),
            ColorTier::Ansi16
        );
    }

    #[test]
    fn mapping() {
        assert_eq!(map(ColorTier::TrueColor, CLAUDE), CLAUDE);
        assert!(matches!(
            map(ColorTier::Color256, CLAUDE),
            Color::Indexed(_)
        ));
        assert_eq!(map(ColorTier::NoColor, CLAUDE), Color::Reset);
        assert_eq!(map(ColorTier::Ansi16, Color::Rgb(0, 0, 0)), Color::Black);
    }

    #[test]
    fn lerp_ends() {
        assert_eq!(lerp(BG, TEXT, 0.0), BG);
        assert_eq!(lerp(BG, TEXT, 1.0), TEXT);
        assert_eq!(lerp(BG, TEXT, f32::NAN), BG);
    }
}
