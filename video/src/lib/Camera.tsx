import React from "react";
import { AbsoluteFill, useCurrentFrame } from "remotion";
import { CameraMotionBlur } from "@remotion/motion-blur";
import { easeInOutExpo } from "./ease";

export type CamPose = { x?: number; y?: number; zoom?: number; rotate?: number; frame: number };

export type CameraProps = {
  /** keyframes sorted by frame; values between them are eased */
  keys: CamPose[];
  easing?: (t: number) => number;
  /** 0 = off. Samples per frame for @remotion/motion-blur (cost is roughly x samples). */
  motionBlurSamples?: number;
  shutterAngle?: number;
  children: React.ReactNode;
};

const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

export const poseAt = (keys: CamPose[], frame: number, easing = easeInOutExpo) => {
  const ks = [...keys].sort((a, b) => a.frame - b.frame);
  if (frame <= ks[0].frame) return { x: ks[0].x ?? 0, y: ks[0].y ?? 0, zoom: ks[0].zoom ?? 1, rotate: ks[0].rotate ?? 0 };
  for (let i = 0; i < ks.length - 1; i++) {
    const a = ks[i], b = ks[i + 1];
    if (frame <= b.frame) {
      const t = easing((frame - a.frame) / (b.frame - a.frame));
      return {
        x: lerp(a.x ?? 0, b.x ?? 0, t), y: lerp(a.y ?? 0, b.y ?? 0, t),
        zoom: lerp(a.zoom ?? 1, b.zoom ?? 1, t), rotate: lerp(a.rotate ?? 0, b.rotate ?? 0, t),
      };
    }
  }
  const l = ks[ks.length - 1];
  return { x: l.x ?? 0, y: l.y ?? 0, zoom: l.zoom ?? 1, rotate: l.rotate ?? 0 };
};

/** 2D swoop wrapper: pans (px), zooms and rolls its children between eased keyframes. */
export const Camera: React.FC<CameraProps> = ({ keys, easing, motionBlurSamples = 0, shutterAngle = 180, children }) => {
  const frame = useCurrentFrame();
  const p = poseAt(keys, frame, easing);
  const inner = (
    <AbsoluteFill
      style={{
        transform: `translate(${-p.x}px, ${-p.y}px) scale(${p.zoom}) rotate(${p.rotate}deg)`,
        transformOrigin: "50% 50%",
      }}
    >
      {children}
    </AbsoluteFill>
  );
  if (motionBlurSamples > 0) {
    return (
      <CameraMotionBlur samples={motionBlurSamples} shutterAngle={shutterAngle}>
        {inner}
      </CameraMotionBlur>
    );
  }
  return inner;
};
