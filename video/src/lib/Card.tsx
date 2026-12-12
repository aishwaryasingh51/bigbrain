import React from "react";
import { interpolate, useCurrentFrame, useVideoConfig } from "remotion";
import { easeOutExpo, ramp } from "./ease";
import { C, FONT_STACK } from "./theme";

export type CardProps = {
  text: string;
  /** frame (inside the parent Sequence) the entrance starts */
  start?: number;
  /** frame the exit starts; omit to hold forever */
  exitAt?: number;
  size?: number; // px
  weight?: number;
  color?: string;
  /** emphasised words get the gradient (Opus to iris to Neon) */
  gradientWords?: string[];
  /** entrance length in frames */
  inFrames?: number;
  /** letter-spacing in em: starts wide, tightens to `tracking` */
  tracking?: number;
  trackingFrom?: number;
  blur?: number; // px at start
  align?: "left" | "center" | "right";
  lineHeight?: number;
  style?: React.CSSProperties;
};

const GRAD = `linear-gradient(95deg, ${C.opusHi}, ${C.iris} 50%, ${C.neonHi})`;

/** Apple-style headline: blur-in, tracking tightens, fades, ease-out-expo. */
export const Card: React.FC<CardProps> = ({
  text, start = 0, exitAt, size = 150, weight = 600, color = C.bone, gradientWords = [],
  inFrames = 48, tracking = -0.035, trackingFrom = 0.04, blur = 28, align = "center", lineHeight = 1.04, style,
}) => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const p = ramp(frame, start, start + inFrames, easeOutExpo);
  const out = exitAt === undefined ? 0 : ramp(frame, exitAt, exitAt + Math.round(fps * 0.5), easeOutExpo);
  const k = p * (1 - out);
  const b = (1 - p) * blur + out * blur * 0.6;
  const ls = interpolate(p, [0, 1], [trackingFrom, tracking]);
  const lines = text.split("\n");
  return (
    <div
      style={{
        fontFamily: FONT_STACK, fontSize: size, fontWeight: weight, color, textAlign: align, lineHeight,
        letterSpacing: `${ls}em`, opacity: k, filter: `blur(${b}px)`,
        transform: `translateY(${(1 - p) * 24 - out * 14}px) scale(${0.97 + 0.03 * p})`,
        willChange: "transform, filter, opacity", ...style,
      }}
    >
      {lines.map((ln, li) => (
        <div key={li}>
          {ln.split(" ").map((w, wi) => {
            const g = gradientWords.map((x) => x.replace(/[.,!?]/g, "")).includes(w.replace(/[.,!?]/g, ""));
            return (
              <span key={wi}>
                {g ? (
                  <span style={{ background: GRAD, WebkitBackgroundClip: "text", color: "transparent" }}>{w}</span>
                ) : (
                  w
                )}{" "}
              </span>
            );
          })}
        </div>
      ))}
    </div>
  );
};
