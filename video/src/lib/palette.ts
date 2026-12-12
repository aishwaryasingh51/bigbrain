// Reel palette (Neon's locked direction). TUI colours stay in theme.ts.
export const P = {
  void: "#06050A",
  opus: "#E07A5F",
  opusHi: "#F6A68D",
  neon: "#6CB4EE",
  neonHi: "#A8D8FF",
  iris: "#B4A0E5",
  amber: "#F4C86E",
  snow: "#F5F4FA",
} as const;

export const SW = 1500; // slab width in CSS px at scale 1
export const SH = SW / 1.75; // 3360x1920 source = 1.75
export const PERSPECTIVE = 1800;
