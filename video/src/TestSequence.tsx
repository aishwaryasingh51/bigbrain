import React from "react";
import { AbsoluteFill, interpolate, Sequence, useCurrentFrame } from "remotion";
import { Camera } from "./lib/Camera";
import { Card } from "./lib/Card";
import { easeInOutExpo, easeOutExpo, ramp } from "./lib/ease";
import { GlassTerminal } from "./lib/GlassTerminal";
import { Starfield } from "./lib/Starfield";
import { TuiClip } from "./lib/TuiClip";
import { C } from "./lib/theme";

/** 6 s test: starfield, headline card, then a camera swoop onto a floating glass terminal playing the thinking clip. */
export const TestSequence: React.FC = () => {
  const f = useCurrentFrame();
  const rise = ramp(f, 90, 190, easeOutExpo);
  const yaw = interpolate(f, [90, 360], [-22, 14], { easing: easeInOutExpo });
  const pitch = interpolate(f, [90, 360], [10, -4], { easing: easeInOutExpo });
  return (
    <AbsoluteFill style={{ background: C.bg }}>
      <Starfield parallaxX={interpolate(f, [0, 360], [0, 160])} />
      <Camera
        motionBlurSamples={6}
        keys={[
          { frame: 0, zoom: 1.0 },
          { frame: 100, zoom: 1.0, y: 0 },
          { frame: 200, zoom: 1.08, x: -40, y: 20 },
          { frame: 290, zoom: 1.0, x: 30 },
          { frame: 360, zoom: 1.35, x: 150, y: -60 },
        ]}
      >
        <Sequence from={0} durationInFrames={120} layout="none">
          <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
            <Card text={"Two minds.\nOne brain."} gradientWords={["brain."]} start={6} exitAt={84} />
          </AbsoluteFill>
        </Sequence>
        <GlassTerminal
          width={1560}
          opacity={rise}
          rotateY={yaw}
          rotateX={pitch}
          translateZ={interpolate(rise, [0, 1], [-900, 0])}
          translateY={interpolate(rise, [0, 1], [180, 0])}
        >
          <Sequence from={90} layout="none">
            <TuiClip clip="thinking" frames={480} />
          </Sequence>
        </GlassTerminal>
        <Sequence from={210} layout="none">
          <AbsoluteFill style={{ justifyContent: "flex-end", alignItems: "center", paddingBottom: 56 }}>
            <Card text="Opus and Neon, thinking together." size={44} weight={500} color={C.muted} start={0} inFrames={40} />
          </AbsoluteFill>
        </Sequence>
      </Camera>
    </AbsoluteFill>
  );
};
