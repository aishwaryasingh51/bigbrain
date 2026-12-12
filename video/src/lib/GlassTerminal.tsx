import React from "react";
import { AbsoluteFill } from "remotion";
import { C } from "./theme";

export type GlassTerminalProps = {
  /** content: usually <TuiClip/> or <Img/> filling the window */
  children: React.ReactNode;
  /** window width in px (height follows aspect) */
  width?: number;
  aspect?: number; // w/h of the TUI frame, 140x40 cells at 10x20 = 1.75
  perspective?: number;
  rotateX?: number; // deg
  rotateY?: number; // deg
  rotateZ?: number; // deg
  translateX?: number;
  translateY?: number;
  translateZ?: number; // px
  scale?: number;
  radius?: number;
  /** 0..1 strength of the diagonal glass reflection */
  reflection?: number;
  /** show the traffic-light title bar */
  titleBar?: boolean;
  glow?: string;
  opacity?: number;
};

/** A floating rounded window with glass reflection and drop shadow. All pose props are plain numbers so they can be interpolated per frame. */
export const GlassTerminal: React.FC<GlassTerminalProps> = ({
  children, width = 1500, aspect = 1.75, perspective = 1800, rotateX = 0, rotateY = 0, rotateZ = 0,
  translateX = 0, translateY = 0, translateZ = 0, scale = 1, radius = 26, reflection = 0.5, titleBar = false,
  glow = C.iris, opacity = 1,
}) => {
  const h = width / aspect;
  return (
    <AbsoluteFill style={{ perspective, alignItems: "center", justifyContent: "center", opacity }}>
      <div
        style={{
          width, height: h, position: "relative", transformStyle: "preserve-3d",
          transform: `translate3d(${translateX}px, ${translateY}px, ${translateZ}px) rotateX(${rotateX}deg) rotateY(${rotateY}deg) rotateZ(${rotateZ}deg) scale(${scale})`,
        }}
      >
        {/* floor shadow + coloured glow */}
        <div
          style={{
            position: "absolute", inset: 0, borderRadius: radius,
            boxShadow: `0 ${h * 0.12}px ${h * 0.18}px -${h * 0.04}px #000000cc, 0 0 ${width * 0.06}px ${glow}22`,
          }}
        />
        <div
          style={{
            position: "absolute", inset: 0, borderRadius: radius, overflow: "hidden", background: C.bg,
            border: `1.5px solid ${C.border}`, boxSizing: "border-box",
          }}
        >
          {titleBar && (
            <div style={{ position: "absolute", top: 0, left: 0, right: 0, height: 34, display: "flex", gap: 9, alignItems: "center", paddingLeft: 16, zIndex: 3 }}>
              {["#ff5f57", "#febc2e", "#28c840"].map((c) => (
                <div key={c} style={{ width: 12, height: 12, borderRadius: 6, background: c, opacity: 0.85 }} />
              ))}
            </div>
          )}
          {children}
          {/* glass reflection: a soft diagonal sheen plus a top-edge highlight */}
          <div
            style={{
              position: "absolute", inset: 0, pointerEvents: "none", opacity: reflection,
              background:
                "linear-gradient(115deg, rgba(255,255,255,0.14) 0%, rgba(255,255,255,0.04) 28%, transparent 42%, transparent 100%)",
              mixBlendMode: "screen",
            }}
          />
          <div
            style={{
              position: "absolute", left: 0, right: 0, top: 0, height: 2, pointerEvents: "none",
              background: "linear-gradient(90deg, transparent, rgba(255,255,255,0.35), transparent)", opacity: reflection,
            }}
          />
        </div>
        {/* mirrored reflection on the floor, fading out */}
        {reflection > 0 && (
          <div
            style={{
              position: "absolute", left: 0, right: 0, top: h + 14, height: h * 0.3, overflow: "hidden",
              opacity: 0.2 * reflection,
              WebkitMaskImage: "linear-gradient(to bottom, #000 0%, transparent 100%)",
              maskImage: "linear-gradient(to bottom, #000 0%, transparent 100%)",
            }}
          >
            <div style={{ position: "absolute", left: 0, right: 0, top: 0, height: h, transform: "scaleY(-1)" }}>{children}</div>
          </div>
        )}
      </div>
    </AbsoluteFill>
  );
};
