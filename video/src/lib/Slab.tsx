import React from "react";
import { AbsoluteFill } from "remotion";
import { PERSPECTIVE, P, SH, SW } from "./palette";
import { Pose, translateFor } from "./rig";

export type SlabProps = {
  pose: Pose;
  /** 0..1 strength of the glass chrome (body, rim, shadow, underglow) */
  chrome?: number;
  /** clipped content (TUI frames) */
  children?: React.ReactNode;
  /** unclipped content in slab plane coordinates (origin = slab top-left) */
  overlay?: React.ReactNode;
  /** content under the clipped layer but inside the 3D plane (e.g. dots before the body exists) */
  sheen?: boolean;
  contentOpacity?: number;
};

/** The floating glass TUI slab. Frameless, 20px radius, gradient rim, deep shadow, underglow, shifting sheen. */
export const Slab: React.FC<SlabProps> = ({ pose, chrome = 1, children, overlay, sheen = true, contentOpacity = 1 }) => {
  const { tx, ty } = translateFor(pose);
  const R = 20;
  return (
    <AbsoluteFill style={{ perspective: PERSPECTIVE, perspectiveOrigin: "50% 50%", alignItems: "center", justifyContent: "center" }}>
      <div
        style={{
          width: SW, height: SH, position: "relative", transformStyle: "preserve-3d",
          transform: `translate3d(${tx}px, ${ty}px, 0px) rotateX(${pose.rx}deg) rotateY(${pose.ry}deg) scale(${pose.s})`,
        }}
      >
        {chrome > 0.001 && (
          <>
            {/* underglow */}
            <div
              style={{
                position: "absolute", left: "-20%", width: "140%", top: "78%", height: "40%", opacity: chrome,
                background: `radial-gradient(ellipse 50% 50% at 50% 50%, ${P.iris}1f, transparent 70%)`,
              }}
            />
            <div
              style={{
                position: "absolute", inset: 0, borderRadius: R, opacity: chrome,
                boxShadow: "0 60px 120px rgba(0,0,0,0.65), 0 20px 40px rgba(0,0,0,0.5)",
              }}
            />
          </>
        )}
        <div style={{ position: "absolute", inset: 0, borderRadius: R, overflow: "hidden" }}>
          <div style={{ position: "absolute", inset: 0, background: "#0B0A10", opacity: chrome }} />
          <div style={{ position: "absolute", inset: 0, opacity: contentOpacity }}>{children}</div>
          {sheen && chrome > 0.001 && (
            <div
              style={{
                position: "absolute", inset: -300, opacity: chrome, pointerEvents: "none",
                transform: `translateX(${pose.ry * 4}px)`,
                background: "linear-gradient(25deg, transparent 30%, rgba(255,255,255,0.06) 50%, transparent 70%)",
              }}
            />
          )}
        </div>
        {chrome > 0.001 && (
          <div
            style={{
              position: "absolute", inset: 0, borderRadius: R, padding: 1, opacity: chrome, pointerEvents: "none",
              background: `linear-gradient(135deg, ${P.opus}, ${P.iris} 50%, ${P.neon})`,
              WebkitMask: "linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0)",
              WebkitMaskComposite: "xor",
              maskComposite: "exclude",
            }}
          />
        )}
        {overlay && <div style={{ position: "absolute", inset: 0 }}>{overlay}</div>}
      </div>
    </AbsoluteFill>
  );
};
