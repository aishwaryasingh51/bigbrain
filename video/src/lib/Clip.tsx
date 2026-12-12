import React from "react";
import { Img, staticFile, useCurrentFrame } from "remotion";

export type ClipMap = [number, number][]; // [video frame, clip frame], piecewise linear, clamped

export const mapClip = (map: ClipMap, f: number) => {
  if (f <= map[0][0]) return map[0][1];
  for (let i = 0; i < map.length - 1; i++) {
    const [f0, c0] = map[i], [f1, c1] = map[i + 1];
    if (f <= f1) return c0 + ((c1 - c0) * (f - f0)) / (f1 - f0);
  }
  return map[map.length - 1][1];
};

const src = (clip: string, i: number) => staticFile(`tui/${clip}/f${String(i).padStart(4, "0")}.png`);

/**
 * Time-remapped PNG-sequence player. Fractional clip frames are blended between the two neighbouring
 * source frames so slow-motion stays smooth. Uses absolute reel frames.
 */
export const Clip: React.FC<{
  clip: string; frames: number; map: ClipMap; opacity?: number; style?: React.CSSProperties; blend?: boolean;
}> = ({ clip, frames, map, opacity = 1, style, blend = true }) => {
  const f = useCurrentFrame();
  const c = Math.min(Math.max(mapClip(map, f), 0), frames - 1);
  const i0 = Math.floor(c);
  const a = c - i0;
  const i1 = Math.min(i0 + 1, frames - 1);
  const base: React.CSSProperties = { position: "absolute", inset: 0, width: "100%", height: "100%", display: "block" };
  return (
    <div style={{ position: "absolute", inset: 0, opacity, ...style }}>
      <Img src={src(clip, i0)} style={base} />
      {blend && a > 0.03 && i1 !== i0 && <Img src={src(clip, i1)} style={{ ...base, opacity: a }} />}
    </div>
  );
};
