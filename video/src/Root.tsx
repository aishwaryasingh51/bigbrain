import React from "react";
import { Composition, delayRender, continueRender } from "remotion";
import { Reel } from "./Reel";
import { TestSequence } from "./TestSequence";
import { waitForFonts } from "./lib/fonts";
import { FPS, H, REEL_FRAMES, TEST_FRAMES, W } from "./lib/theme";

export const Root: React.FC = () => {
  const [h] = React.useState(() => delayRender("fonts"));
  React.useEffect(() => {
    waitForFonts().then(() => continueRender(h));
  }, [h]);
  return (
    <>
      {/* Duration: change REEL_FRAMES in src/lib/theme.ts (or pass --frames at render time). */}
      <Composition id="Reel" component={Reel} durationInFrames={REEL_FRAMES} fps={FPS} width={W} height={H} />
      <Composition id="Test" component={TestSequence} durationInFrames={TEST_FRAMES} fps={FPS} width={W} height={H} />
    </>
  );
};
