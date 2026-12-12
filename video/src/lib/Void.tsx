import React, { useMemo } from "react";
import { AbsoluteFill, random, staticFile, useCurrentFrame, useVideoConfig } from "remotion";
import { P } from "./palette";

/** Void background: breathing warm/cool blooms plus an 80-particle three-layer starfield with camera parallax. */
export const Void: React.FC<{ rx?: number; ry?: number; boost?: number }> = ({ rx = 0, ry = 0, boost = 1 }) => {
  const f = useCurrentFrame();
  const { width: W, height: H } = useVideoConfig();
  const t = f / 60;
  const stars = useMemo(
    () =>
      Array.from({ length: 80 }, (_, i) => {
        const layer = i % 3; // 0 far, 2 near
        return {
          x: random(`vx${i}`) * W, y: random(`vy${i}`) * H, layer,
          r: 1 + random(`vr${i}`) * 1.5 * (0.6 + layer * 0.25),
          a: 0.2 + random(`va${i}`) * 0.6, ph: random(`vp${i}`) * 6.28, sp: 0.5 + random(`vs${i}`),
        };
      }),
    [W, H],
  );
  const breathe = (ph: number) => 0.82 + 0.18 * Math.sin((t / 8) * 2 * Math.PI + ph);
  const par = 0.15 * (ry * 14 + rx * 14);
  return (
    <AbsoluteFill style={{ background: P.void }}>
      <AbsoluteFill style={{ background: bloom(0.2, 0.55, P.opus, 0.18 * breathe(0) * boost) }} />
      <AbsoluteFill style={{ background: bloom(0.8, 0.45, P.neon, 0.16 * breathe(Math.PI) * boost) }} />
      <svg width={W} height={H} style={{ position: "absolute", inset: 0 }}>
        {stars.map((s, i) => {
          const z = 0.4 + s.layer * 0.3;
          const x = (((s.x + 2 * t * z + par * z * 3) % W) + W) % W;
          const y = (((s.y + rx * 0.15 * 14 * z) % H) + H) % H;
          const tw = 0.7 + 0.3 * Math.sin(t * s.sp * 2 + s.ph);
          return <circle key={i} cx={x} cy={y} r={s.r} fill={P.snow} opacity={s.a * tw} />;
        })}
      </svg>
      <AbsoluteFill style={{ background: "radial-gradient(ellipse 85% 85% at 50% 50%, transparent 55%, #00000088 100%)" }} />
      {/* film grain: dithers the dark gradients so H.264 does not band them */}
      <AbsoluteFill
        style={{
          backgroundImage: `url(${staticFile("fx/grain.png")})`, backgroundSize: "512px 512px",
          backgroundPosition: `${(f * 137) % 512}px ${(f * 91) % 512}px`, opacity: 1, mixBlendMode: "plus-lighter",
        }}
      />
    </AbsoluteFill>
  );
};

/** eased radial bloom (smooth falloff, no visible disc edge) */
const bloom = (cx: number, cy: number, col: string, a: number) => {
  const stops = [1, 0.8, 0.55, 0.32, 0.15, 0.05, 0].map((m, i, arr) => `${col}${hex(a * m)} ${Math.round((i / (arr.length - 1)) * 100)}%`);
  return `radial-gradient(circle 900px at ${cx * 100}% ${cy * 100}%, ${stops.join(", ")})`;
};

const hex = (a: number) => Math.round(Math.min(1, Math.max(0, a)) * 255).toString(16).padStart(2, "0");
