import { loadFont } from "@remotion/google-fonts/Inter";

// SF Pro is licensed to Apple platforms and is not bundled: it is used when the
// machine has it installed (first in FONT_STACK). Inter is the bundled fallback.
export const { fontFamily: interFamily, waitUntilDone: waitForFonts } = loadFont("normal", {
  weights: ["300", "500", "600", "700"],
  subsets: ["latin"],
});
