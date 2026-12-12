import React, { useMemo } from "react";
import { AbsoluteFill, random, useCurrentFrame, useVideoConfig } from "remotion";
import { C } from "./theme";

export type StarfieldProps = {
  count?: number;
  /** pixels per second of horizontal drift of the nearest layer */
  drift?: number;
  /** extra parallax offset in px (e.g. driven by a camera) */
  parallaxX?: number;
  parallaxY?: number;
  seed?: string;
  /** adds an obsidian radial vignette + faint iris nebula */
  nebula?: boolean;
};

export const Starfield: React.FC<StarfieldProps> = ({
  count = 220, drift = 6, parallaxX = 0, parallaxY = 0, seed = "bb", nebula = true,
}) => {
  const frame = useCurrentFrame();
  const { width, height, fps } = useVideoConfig();
  const t = frame / fps;
  const stars = useMemo(
    () =>
      Array.from({ length: count }, (_, i) => {
        const z = 0.15 + random(`${seed}z${i}`) * 0.85; // depth: bigger = nearer
        return {
          x: random(`${seed}x${i}`) * width, y: random(`${seed}y${i}`) * height, z,
          r: 0.5 + z * 1.6, phase: random(`${seed}p${i}`) * 6.28, speed: 0.4 + random(`${seed}s${i}`) * 1.2,
          tint: random(`${seed}t${i}`) < 0.12 ? C.opusHi : random(`${seed}u${i}`) < 0.2 ? C.neonHi : "#ffffff",
        };
      }),
    [count, seed, width, height],
  );
  return (
    <AbsoluteFill style={{ background: C.bg }}>
      {nebula && (
        <AbsoluteFill
          style={{
            background:
              `radial-gradient(ellipse 60% 50% at 50% 55%, ${C.iris}14, transparent 70%),` +
              `radial-gradient(ellipse 80% 80% at 50% 50%, transparent 50%, #00000066 100%)`,
          }}
        />
      )}
      <svg width={width} height={height} style={{ position: "absolute", inset: 0 }}>
        {stars.map((s, i) => {
          const x = (((s.x + drift * s.z * t + parallaxX * s.z) % width) + width) % width;
          const y = (((s.y + parallaxY * s.z) % height) + height) % height;
          const tw = 0.55 + 0.45 * Math.sin(t * s.speed * 2 + s.phase);
          return <circle key={i} cx={x} cy={y} r={s.r} fill={s.tint} opacity={(0.25 + 0.6 * s.z) * tw} />;
        })}
      </svg>
    </AbsoluteFill>
  );
};
