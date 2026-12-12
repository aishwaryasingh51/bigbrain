// Values copied from tui/src/theme.rs.
export const C = {
  bg: "#0b0a10", // BG 11,10,16
  chrome: "#111018", // CHROME_BAR
  fill: "#12101a", // FILL
  card: "#161422", // CARD
  border: "#2b2738", // BORDER
  text: "#e6deea", // TEXT
  bone: "#ece4ee", // BONE
  muted: "#5c566e", // MUTED
  opus: "#e07a5f", // CLAUDE (terracotta)
  opusHi: "#f4a382", // CLAUDE_HI
  opusDeep: "#4a241c",
  neon: "#6cb4ee", // GEMINI (ice blue)
  neonHi: "#9cd4ff",
  neonDeep: "#1a334b",
  iris: "#b4a0e5", // IRIS accent
  warning: "#f4c86e",
} as const;

export const FPS = 60;
// Change the reel length here (frames). 42 s * 60 fps = 2520.
export const REEL_FRAMES = 2520;
export const TEST_FRAMES = 6 * FPS;
export const W = 1920;
export const H = 1080;

export const FONT_STACK =
  '"SF Pro Display", "SF Pro", -apple-system, "Inter", system-ui, sans-serif';
