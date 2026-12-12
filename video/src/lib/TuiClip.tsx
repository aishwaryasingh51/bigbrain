import React from "react";
import { Img, staticFile, useCurrentFrame } from "remotion";

export type TuiClipProps = {
  /** folder under public/tui, e.g. "thinking" */
  clip: string;
  frames: number;
  /** first frame of the clip to show (trim) */
  from?: number;
  /** loop instead of holding the last frame */
  loop?: boolean;
  /** playback rate in clip frames per video frame (1 = real time at 60 fps) */
  rate?: number;
  style?: React.CSSProperties;
};

/** Plays a PNG sequence from public/tui/<clip>/fNNNN.png (see tools/render-media/reel_assets.py). */
export const TuiClip: React.FC<TuiClipProps> = ({ clip, frames, from = 0, loop = false, rate = 1, style }) => {
  const frame = useCurrentFrame();
  let i = Math.floor(from + frame * rate);
  i = loop ? ((i % frames) + frames) % frames : Math.min(Math.max(i, 0), frames - 1);
  return (
    <Img
      src={staticFile(`tui/${clip}/f${String(i).padStart(4, "0")}.png`)}
      style={{ width: "100%", height: "100%", display: "block", ...style }}
    />
  );
};
