import { Easing, interpolate, spring } from "remotion";

export const easeOutExpo = Easing.out(Easing.exp);
export const easeInOutExpo = Easing.inOut(Easing.exp);
export const easeInOutCubic = Easing.inOut(Easing.cubic);

/** 0..1 progress between two frames with an easing curve. */
export const ramp = (
  frame: number, from: number, to: number, easing: (t: number) => number = easeOutExpo,
) => interpolate(frame, [from, to], [0, 1], { easing, extrapolateLeft: "clamp", extrapolateRight: "clamp" });

/** Soft spring (no overshoot) as 0..1 from a start frame. */
export const soft = (frame: number, fps: number, start = 0, durationInFrames = 40) =>
  spring({ frame: frame - start, fps, durationInFrames, config: { damping: 200 } });
