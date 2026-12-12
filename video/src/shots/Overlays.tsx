import React from "react";
import { spring, useCurrentFrame } from "remotion";
import { FONT_STACK } from "../lib/theme";
import { P, SH, SW } from "../lib/palette";
import { E, clamp01, prog } from "../lib/rig";
import { Assemble } from "./Assemble";

const px = (u: number, v: number) => ({ x: u * SW, y: v * SH });

/** Bulb bloom: ring + glow, 20-frame spring 0 -> 1.15 -> 1. */
const Bloom: React.FC<{ at: number; u: number; v: number; color: string; hi: string }> = ({ at, u, v, color, hi }) => {
  const f = useCurrentFrame();
  const t = f - at;
  if (t < 0 || t > 70) return null;
  const sc = spring({ frame: t, fps: 60, config: { stiffness: 220, damping: 11, mass: 0.6 } });
  const { x, y } = px(u, v);
  const fade = 1 - prog(f, at + 30, at + 70, E.expoSoft);
  const ring = prog(f, at, at + 34, E.expoOut);
  return (
    <g opacity={fade}>
      <circle cx={x} cy={y} r={46 * sc} fill={color} opacity={0.22} />
      <circle cx={x} cy={y} r={20 * sc} fill={hi} opacity={0.35} />
      <circle cx={x} cy={y} r={10 + 54 * ring} fill="none" stroke={hi} strokeWidth={2.2 * (1 - ring) + 0.4} opacity={0.9 * (1 - ring)} />
      <circle cx={x} cy={y} r={5 * sc} fill={P.snow} opacity={0.9} />
    </g>
  );
};

/** Everything that lives in slab-plane coordinates but must not be clipped by the slab. */
export const Overlays: React.FC = () => {
  const f = useCurrentFrame();
  const assembleOp = f < 335 ? 1 : 1 - prog(f, 335, 365, E.linear);

  // 4A: iris pulse + flare where the spark crosses the midline (~f750)
  const mid = px(0.5, 0.27);
  const pulse = f >= 736 && f <= 830 ? Math.sin(Math.PI * clamp01((f - 736) / 94)) : 0;
  const flare = f >= 740 && f <= 800 ? E.expoOut(clamp01((f - 744) / 16)) * (1 - prog(f, 758, 800, E.expoSoft)) : 0;

  // 7: approval confirm button (slab uv from the source frame)
  const btn = px(0.5964, 0.7375);
  const BW = 118, BH = 22;
  const press1 = f >= 1830 && f < 1858 ? prog(f, 1830, 1858, E.expoOut) : 0;
  const snow = f >= 1890 && f < 1900 ? 1 - prog(f, 1890, 1900, E.linear) * 0.4 : 0;
  const check = prog(f, 1898, 1908, E.expoSoft);
  const chip = px(0.5, 0.83);
  const tab = f >= 1470 && f < 1520 ? prog(f, 1470, 1520, E.expoOut) : 0;

  return (
    <>
      {f >= 210 && f < 370 && <Assemble opacity={assembleOp} />}
      <svg width={SW} height={SH} style={{ position: "absolute", left: 0, top: 0, overflow: "visible" }}>
        <defs>
          <radialGradient id="irisPulse"><stop offset="0" stopColor={P.snow} stopOpacity="0.9" /><stop offset="0.25" stopColor={P.iris} stopOpacity="0.45" /><stop offset="1" stopColor={P.iris} stopOpacity="0" /></radialGradient>
          <linearGradient id="flare" x1="0" x2="1"><stop offset="0" stopColor={P.opusHi} stopOpacity="0" /><stop offset="0.5" stopColor={P.snow} stopOpacity="1" /><stop offset="1" stopColor={P.neonHi} stopOpacity="0" /></linearGradient>
        </defs>
        {pulse > 0 && <circle cx={mid.x} cy={mid.y} r={170 * (0.5 + 0.5 * pulse)} fill="url(#irisPulse)" opacity={pulse * 0.8} />}
        {flare > 0 && <rect x={mid.x - 260 * flare} y={mid.y - 1.2} width={520 * flare} height={2.4} fill="url(#flare)" opacity={flare} />}
        <Bloom at={960} u={0.19} v={0.805} color={P.opus} hi={P.opusHi} />
        <Bloom at={1020} u={0.505} v={0.805} color={P.iris} hi={P.snow} />
        <Bloom at={1080} u={0.82} v={0.81} color={P.neon} hi={P.neonHi} />
        {tab > 0 && (
          <rect x={chip.x - 470 - 30 * tab} y={chip.y - 13 - 10 * tab} width={940 + 60 * tab} height={26 + 20 * tab} rx={8}
            fill="none" stroke={P.iris} strokeWidth={2} opacity={0.8 * (1 - tab)} />
        )}
        {press1 > 0 && (
          <rect x={btn.x - BW / 2 - 14 * press1} y={btn.y - BH / 2 - 8 * press1} width={BW + 28 * press1} height={BH + 16 * press1} rx={6}
            fill="none" stroke={P.amber} strokeWidth={2} opacity={1 - press1} />
        )}
        {f >= 1890 && f < 1980 && (
          <g>
            <rect x={btn.x - BW / 2} y={btn.y - BH / 2} width={BW} height={BH} rx={3} fill={P.iris} opacity={check} />
            <rect x={btn.x - BW / 2 - 4} y={btn.y - BH / 2 - 4} width={BW + 8} height={BH + 8} rx={6} fill={P.snow} opacity={snow * (1 - check * 0.6)} />
            <text x={btn.x} y={btn.y + 5.5} textAnchor="middle" fontFamily={FONT_STACK} fontWeight={700} fontSize={15} fill="#17122a" opacity={check}>{"✓ Approved"}</text>
          </g>
        )}
      </svg>
    </>
  );
};
