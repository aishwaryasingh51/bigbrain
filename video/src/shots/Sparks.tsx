import React from "react";
import { useCurrentFrame, useVideoConfig } from "remotion";
import { P } from "../lib/palette";
import { E, clamp01, prog } from "../lib/rig";

const expoIn = (t: number) => (t <= 0 ? 0 : Math.pow(2, 10 * t - 10));

/** Shot 1: a terracotta and an ice-blue spark spiral inward and collide at f210. */
const sparkPos = (k: number, f: number) => {
  const t = clamp01(f / 210);
  const r = 620 * (1 - expoIn(t));
  const ang = k * Math.PI + 0.6 + 2.2 * 2 * Math.PI * (0.5 * t + 0.5 * t * t);
  const tilt = (-14 * Math.PI) / 180;
  const ex = r * Math.cos(ang), ey = 0.4 * r * Math.sin(ang);
  return { x: 960 + ex * Math.cos(tilt) - ey * Math.sin(tilt), y: 560 + ex * Math.sin(tilt) + ey * Math.cos(tilt), r };
};

export const Sparks: React.FC = () => {
  const f = useCurrentFrame();
  const { width: W, height: H } = useVideoConfig();
  if (f > 262) return null;
  const fadeIn = prog(f, 0, 30, E.expoSoft);
  const sparks = f < 210 ? [0, 1] : [];
  const flashT = (f - 210) / 24;
  return (
    <svg width={W} height={H} style={{ position: "absolute", inset: 0, mixBlendMode: "screen" }}>
      <defs>
        <radialGradient id="gO"><stop offset="0" stopColor={P.opusHi} stopOpacity="0.9" /><stop offset="0.35" stopColor={P.opus} stopOpacity="0.4" /><stop offset="1" stopColor={P.opus} stopOpacity="0" /></radialGradient>
        <radialGradient id="gN"><stop offset="0" stopColor={P.neonHi} stopOpacity="0.9" /><stop offset="0.35" stopColor={P.neon} stopOpacity="0.4" /><stop offset="1" stopColor={P.neon} stopOpacity="0" /></radialGradient>
        <radialGradient id="gF"><stop offset="0" stopColor={P.snow} stopOpacity="1" /><stop offset="0.25" stopColor={P.snow} stopOpacity="0.6" /><stop offset="0.6" stopColor={P.iris} stopOpacity="0.25" /><stop offset="1" stopColor={P.iris} stopOpacity="0" /></radialGradient>
      </defs>
      {sparks.map((k) => {
        const hi = k === 0 ? P.opusHi : P.neonHi;
        const g = k === 0 ? "url(#gO)" : "url(#gN)";
        const trail = Array.from({ length: 150 }, (_, j) => {
          const p = sparkPos(k, f - (j + 1) * 0.45);
          const a = Math.pow(1 - j / 150, 1.6);
          return <circle key={j} cx={p.x} cy={p.y} r={1.2 + 5.5 * a} fill={hi} opacity={0.5 * a * fadeIn} />;
        });
        const p = sparkPos(k, f);
        const grow = 1 + 0.5 * expoIn(clamp01(f / 210));
        return (
          <g key={k}>
            {trail}
            <circle cx={p.x} cy={p.y} r={90 * grow} fill={g} opacity={fadeIn} />
            <circle cx={p.x} cy={p.y} r={8} fill={P.snow} opacity={fadeIn} />
          </g>
        );
      })}
      {f >= 210 && flashT < 1.2 && (
        <g>
          <circle cx={960} cy={560} r={300 * (0.2 + 2.2 * E.expoOut(clamp01(flashT)))} fill="url(#gF)" opacity={1 - E.expoOut(clamp01(flashT * 0.9))} />
          <circle cx={960} cy={560} r={500 * E.expoOut(clamp01((f - 210) / 40))} fill="none" stroke={P.snow} strokeWidth={3} opacity={0.35 * (1 - clamp01((f - 210) / 40))} />
        </g>
      )}
      {(f === 210 || f === 211) && <rect width={W} height={H} fill={P.snow} opacity={f === 210 ? 0.35 : 0.15} />}
    </svg>
  );
};
