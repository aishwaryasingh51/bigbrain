import React from "react";
import { useCurrentFrame } from "remotion";
import { P, } from "./palette";
import { FONT_STACK } from "./theme";
import { E, prog } from "./rig";

export type Accent = Record<string, string>; // word -> css colour or gradient

export const GRAD = {
  opusIris: `linear-gradient(95deg, ${P.opusHi}, ${P.opus} 15%, ${P.iris})`,
  irisIce: `linear-gradient(95deg, ${P.iris}, ${P.neonHi})`,
  all: `linear-gradient(95deg, ${P.opusHi}, ${P.iris} 50%, ${P.neonHi})`,
};

/** Kinetic caption. Reveal 16f (opacity, translateY 22->0, blur 10->0), exit 10f reverse. Absolute reel frames. */
export const Cap: React.FC<{
  lines: string[]; start: number; end: number; size?: number; weight?: number; align?: "left" | "center" | "right";
  accent?: Accent; color?: string; style?: React.CSSProperties; tracking?: number; stagger?: number; inF?: number; outF?: number;
}> = ({ lines, start, end, size = 72, weight = 600, align = "center", accent = {}, color = P.snow, style, tracking = -0.035, stagger = 0, inF = 16, outF = 10 }) => {
  const f = useCurrentFrame();
  if (f < start - 1 || f > end + outF + 1) return null;
  const clean = (w: string) => w.replace(/[.,!?&]/g, "");
  return (
    <div
      style={{
        position: "absolute", fontFamily: FONT_STACK, fontSize: size, fontWeight: weight, color, textAlign: align,
        letterSpacing: `${tracking}em`, lineHeight: 1.06, willChange: "transform, opacity, filter", ...style,
      }}
    >
      {lines.map((ln, li) => {
        const s = start + li * stagger;
        const pin = prog(f, s, s + inF, E.expoSoft);
        const pout = prog(f, end, end + outF, E.expoSoft);
        const op = pin * (1 - pout);
        const ty = (1 - pin) * 22 - pout * 12;
        const bl = (1 - pin) * 10 + pout * 10;
        return (
          <div key={li} style={{ opacity: op, transform: `translateY(${ty}px)`, filter: bl > 0.05 ? `blur(${bl}px)` : undefined, textShadow: "0 2px 36px rgba(6,5,10,0.55)" }}>
            {ln.split(" ").map((w, wi, arr) => {
              const ac = accent[clean(w)];
              const isGrad = ac && ac.includes("gradient");
              return (
                <span key={wi}>
                  {ac ? (
                    <span style={isGrad ? { backgroundImage: ac, WebkitBackgroundClip: "text", color: "transparent", textShadow: "none", paddingRight: "0.04em" } : { color: ac }}>{w}</span>
                  ) : (
                    w
                  )}
                  {wi < arr.length - 1 ? " " : ""}
                </span>
              );
            })}
          </div>
        );
      })}
    </div>
  );
};

/** Soft void scrim that fades with a caption. */
export const Scrim: React.FC<{ start: number; end: number; style: React.CSSProperties; inF?: number; outF?: number }> = ({ start, end, style, inF = 16, outF = 10 }) => {
  const f = useCurrentFrame();
  const o = prog(f, start, start + inF, E.expoSoft) * (1 - prog(f, end, end + outF, E.expoSoft));
  if (o < 0.005) return null;
  return <div style={{ position: "absolute", pointerEvents: "none", opacity: o, ...style }} />;
};
