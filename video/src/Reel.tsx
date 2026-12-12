import React from "react";
import { AbsoluteFill, Audio, staticFile, useCurrentFrame } from "remotion";
import { CameraMotionBlur } from "@remotion/motion-blur";
import { Cap, GRAD, Scrim } from "./lib/Cap";
import { Clip } from "./lib/Clip";
import { P, SH, SW } from "./lib/palette";
import { CamKey, E, clamp01, poseAt, prog, slabToScreen } from "./lib/rig";
import { Slab } from "./lib/Slab";
import { Void } from "./lib/Void";
import { Assemble } from "./shots/Assemble";
import { Overlays } from "./shots/Overlays";
import { Sparks } from "./shots/Sparks";

// ---------------------------------------------------------------- camera
// Focus points are slab uv; ox/oy say where on screen (px from centre) the focus lands.
export const KEYS: CamKey[] = [
  { f: 0, rx: 0, ry: 0, s: 1, u: 0.5, v: 0.485, ease: E.sineInOut },
  { f: 210, rx: 10, ry: -20, s: 2.3, u: 0.5, v: 0.485, ease: E.quintOut },
  { f: 330, rx: 6, ry: -10, s: 2.1, u: 0.5, v: 0.485, ease: E.quintInOut },
  { f: 390, rx: 4, ry: -8, s: 1.7, u: 0.5, v: 0.5, ease: E.quintOut },
  { f: 480, rx: 2, ry: 0, s: 0.94, u: 0.5, v: 0.5, ease: E.expoOut },
  { f: 530, rx: 8, ry: -5, s: 1.75, u: 0.5, v: 0.79, oy: 110, ease: E.sineInOut },
  { f: 660, rx: 8.4, ry: -4.6, s: 1.8, u: 0.5, v: 0.79, oy: 110, ease: E.expoOut },
  { f: 695, rx: 4, ry: 0, s: 1.7, u: 0.44, v: 0.36, oy: -185, ease: E.sineInOut },
  { f: 760, rx: 4, ry: 0, s: 1.7, u: 0.49, v: 0.33, oy: -185, ease: E.linear },
  { f: 870, rx: 4, ry: 0, s: 1.7, u: 0.555, v: 0.33, oy: -185, ease: E.quintOut },
  { f: 890, rx: 6, ry: 0, s: 1.7, u: 0.5, v: 0.34, oy: -185, ease: E.sineInOut },
  { f: 975, rx: 11, ry: 2, s: 1.22, u: 0.5, v: 0.6, oy: -30, ease: E.sineInOut },
  { f: 1140, rx: 11, ry: 3, s: 1.2, u: 0.5, v: 0.66, oy: 10, ease: E.quintInOut },
  { f: 1230, rx: 3, ry: 0, s: 0.9, u: 0.5, v: 0.5, oy: 70, ease: E.sineInOut },
  { f: 1440, rx: 3, ry: 0, s: 1.0, u: 0.5, v: 0.5, oy: 55, ease: E.expoOut },
  { f: 1475, rx: 4, ry: 2, s: 1.32, u: 0.5, v: 0.885, oy: 200, ease: E.quintOut },
  { f: 1702, rx: 4, ry: 2, s: 1.34, u: 0.5, v: 0.885, oy: 200, ease: E.sineInOut },
  { f: 1746, rx: 5, ry: -3, s: 1.05, u: 0.5, v: 0.62, oy: 40, ease: E.sineInOut },
  { f: 1795, rx: 4, ry: -2, s: 1.22, u: 0.5, v: 0.72, oy: 120, ease: E.sineInOut },
  { f: 1979, rx: 4, ry: -2.5, s: 1.24, u: 0.5, v: 0.72, oy: 120, ease: E.linear },
  // montage: hard cuts, slow push on each beat
  { f: 1980, rx: 0, ry: 3, s: 0.98, u: 0.5, v: 0.5, oy: -90, ease: E.sineInOut },
  { f: 2069, rx: 0, ry: 0, s: 1.05, u: 0.5, v: 0.5, oy: -90, ease: E.linear },
  { f: 2070, rx: 0, ry: -3, s: 0.98, u: 0.5, v: 0.5, oy: -90, ease: E.sineInOut },
  { f: 2159, rx: 0, ry: 0, s: 1.05, u: 0.5, v: 0.5, oy: -90, ease: E.linear },
  { f: 2160, rx: 0, ry: 3, s: 0.98, u: 0.5, v: 0.5, oy: -90, ease: E.sineInOut },
  { f: 2249, rx: 0, ry: 0, s: 1.05, u: 0.5, v: 0.5, oy: -90, ease: E.linear },
  // finale: pull back from the cortex to the void
  { f: 2250, rx: 0, ry: 0, s: 1.9, u: 0.5, v: 0.485, oy: -150, ease: E.quintInOut },
  { f: 2305, rx: 0, ry: 0, s: 1.1, u: 0.5, v: 0.485, oy: -185, ease: E.linear },
  { f: 2520, rx: 0, ry: 0, s: 1.06, u: 0.5, v: 0.485, oy: -185 },
];

// [from, to, samples, shutterAngle]: only a hint of blur on the fastest moves
const MB_WINDOWS: [number, number, number, number][] = [
  [205, 245, 6, 120], [482, 545, 4, 20], [660, 710, 4, 20], [868, 905, 4, 20], [1440, 1495, 4, 20],
  [1702, 1790, 3, 20], [2250, 2330, 4, 30],
];

const hardCut = (f: number) => f === 1980 || f === 2070 || f === 2160;

export const usePose = (f: number) => {
  const p = poseAt(KEYS, f);
  const wob = f < 1980 || f >= 2250 ? 0 : 0;
  const idle = f >= 480 && f < 1980 ? 0.25 * Math.sin((f / 360) * 2 * Math.PI) : 0;
  return { ...p, ry: p.ry + idle + wob };
};

const Scene: React.FC = () => {
  const f = useCurrentFrame();
  const pose = usePose(f);
  const chrome = prog(f, 390, 480, E.quintOut) * (f >= 2250 ? 0 : 1);
  const montage = f >= 1980 && f < 2250;

  // ----- slab content timeline
  const idleOn = f >= 380 && f < 680;
  const idleOp = prog(f, 390, 480, E.quintOut);
  const brainIdleOp = prog(f, 335, 365, E.linear);
  const finaleBrain = prog(f, 2250, 2275, E.linear);
  const brainFrame = f >= 2250 ? 30 + ((f - 2250) % 90) : f < 365 ? Math.max(0, f - 335) : 30 + ((f - 365) % 90);

  return (
    <>
      <Void rx={pose.rx} ry={pose.ry} />
      <Sparks />
      <Slab
        pose={pose}
        chrome={chrome}
        contentOpacity={f >= 2250 ? 0 : 1}
        overlay={
          <>
            <Overlays />
            {f >= 2250 && (
              <Clip clip="brain-idle" frames={120} map={[[0, brainFrame], [9999, brainFrame]]} opacity={finaleBrain}
                style={{ filter: "brightness(2.3) saturate(1.3) drop-shadow(0 0 22px rgba(180,160,229,0.7)) drop-shadow(0 0 60px rgba(108,180,238,0.35))" }} />
            )}
          </>
        }
      >
        {/* brain boot (f335-480) and finale cortex */}
        {f >= 335 && f < 484 && <Clip clip="brain-idle" frames={120} map={[[0, brainFrame], [9999, brainFrame]]} opacity={brainIdleOp} />}
        {idleOn && (
          <Clip clip="idle-prompt" frames={144} opacity={idleOp}
            map={[[390, 24], [500, 31], [620, 100], [660, 120], [674, 134]]} />
        )}
        {f >= 662 && f < 880 && (
          <Clip clip="thinking" frames={480} opacity={prog(f, 664, 674, E.linear)}
            map={[[666, 6], [700, 54], [750, 108], [800, 122], [870, 150]]} />
        )}
        {f >= 862 && f < 1160 && (
          <Clip clip="thinking" frames={480} opacity={prog(f, 864, 876, E.linear)}
            map={[[870, 96], [960, 132], [1020, 152], [1080, 176], [1140, 262], [1165, 290]]} />
        )}
        {f >= 1138 && f < 1330 && (
          <Clip clip="answer-morph" frames={156} opacity={prog(f, 1140, 1158, E.linear)} blend={false}
            map={[[1140, 0], [1206, 33], [1320, 155]]} />
        )}
        {f >= 1316 && f < 1442 && (
          <Clip clip="answer-scroll" frames={84} opacity={prog(f, 1318, 1328, E.linear)}
            map={[[1326, 0], [1420, 83]]} />
        )}
        {f >= 1428 && f < 1748 && (
          <Clip clip="disagreement" frames={132} opacity={prog(f, 1430, 1440, E.linear) * (1 - prog(f, 1736, 1746, E.linear))}
            map={[[1430, 0], [1464.5, 0], [1470, 5.5], [1596, 131]]} />
        )}
        {f >= 1742 && f < 1982 && (
          <Clip clip="approval-risky" frames={216} opacity={prog(f, 1745, 1757, E.linear)}
            map={[[1704, 0], [1830, 126], [1894, 170], [2000, 170]]} />
        )}
        {f >= 1980 && f < 2070 && <Clip clip="help" frames={102} map={[[1980, 6], [2070, 96]]} />}
        {f >= 2070 && f < 2160 && <Montage8b />}
        {f >= 2160 && f < 2252 && <Clip clip="peek" frames={108} map={[[2160, 6], [2200, 46], [2252, 54]]} />}
      </Slab>
    </>
  );
};

const Montage8b: React.FC = () => {
  const f = useCurrentFrame();
  const wipe = prog(f, 2090, 2140, E.quintInOut);
  return (
    <>
      <Clip clip="fallback-default" frames={180} map={[[2070, 0], [2160, 90]]} />
      <div style={{ position: "absolute", inset: 0, clipPath: `inset(0 ${100 - wipe * 100}% 0 0)` }}>
        <Clip clip="fallback-ascii" frames={180} map={[[2070, 0], [2160, 90]]} />
      </div>
      {wipe > 0 && wipe < 1 && (
        <div style={{ position: "absolute", left: `${wipe * 100}%`, top: 0, bottom: 0, width: 3, marginLeft: -1.5, background: `linear-gradient(${P.opusHi}, ${P.iris}, ${P.neonHi})`, boxShadow: `0 0 28px 4px ${P.iris}88` }} />
      )}
    </>
  );
};

const Captions: React.FC = () => {
  const f = useCurrentFrame();
  return (
    <>
      <Cap lines={["Two minds."]} start={20} end={180} size={108} weight={700} style={{ left: 0, right: 0, top: 120 }}
        accent={{ Two: P.opusHi, minds: P.neonHi }} />
      <Cap lines={["One brain."]} start={230} end={370} size={96} weight={700} align="left" style={{ left: 120, bottom: 110 }}
        accent={{ brain: GRAD.irisIce }} />
      
      <Cap lines={["Ask once."]} start={490} end={640} size={76} style={{ left: 0, right: 0, bottom: 215 }} />
      <Scrim start={664} end={940} inF={14} outF={24} style={{ left: 0, right: 0, top: 0, height: 170, background: `linear-gradient(to bottom, ${P.void}, ${P.void} 45%, ${P.void}00)` }} />
      <Scrim start={690} end={850} style={{ left: 0, bottom: 0, width: 1000, height: 520, background: `radial-gradient(ellipse 100% 100% at 0% 100%, ${P.void}f0, ${P.void}aa 45%, ${P.void}00 100%)` }} />
      <Cap lines={["Claude & Gemini.", "Equal halves."]} start={690} end={850} size={68} stagger={8} align="left" style={{ left: 110, bottom: 80 }}
        accent={{ Claude: P.opusHi, Gemini: P.neonHi, Equal: GRAD.all, halves: GRAD.all }} />
      <Scrim start={925} end={1120} style={{ left: 0, top: 0, width: 1100, height: 700, background: `radial-gradient(ellipse 100% 100% at 0% 0%, ${P.void}f0, ${P.void}aa 45%, ${P.void}00 100%)` }} />
      <Cap lines={["They think.", "Limbs do."]} start={925} end={1120} size={76} stagger={10} align="left" style={{ left: 110, top: 70 }}
        accent={{ Limbs: GRAD.opusIris }} />
      <Cap lines={["One answer."]} start={1190} end={1340} size={76} style={{ left: 0, right: 0, top: 78 }} accent={{ answer: GRAD.all }} />
      <Scrim start={1450} end={1690} style={{ left: 0, right: 0, top: 0, height: 480, background: `linear-gradient(to bottom, ${P.void}, ${P.void} 62%, ${P.void}00)` }} />
      <Cap lines={["See where", "they disagree."]} start={1450} end={1690} size={76} stagger={8} style={{ left: 0, right: 0, top: 70 }}
        accent={{ disagree: GRAD.all }} />
      <Scrim start={1725} end={1965} style={{ left: 0, top: 0, width: 1000, height: 560, background: `radial-gradient(ellipse 100% 100% at 0% 0%, ${P.void}e6, ${P.void}99 45%, ${P.void}00 100%)` }} />
      <Cap lines={["You stay", "in control."]} start={1725} end={1965} size={76} stagger={8} align="left" style={{ left: 110, top: 60 }}
        accent={{ control: P.amber }} />
      <Scrim start={1984} end={2060} inF={10} outF={8} style={{ left: 0, right: 0, bottom: 0, height: 300, background: `linear-gradient(to top, ${P.void}ee, ${P.void}00)` }} />
      <Cap lines={["60 fps. Rust."]} start={1984} end={2060} inF={10} outF={8} size={76} style={{ left: 0, right: 0, bottom: 70 }} accent={{ Rust: P.opusHi }} />
      <Cap lines={["Any terminal."]} start={2074} end={2150} inF={10} outF={8} size={76} style={{ left: 0, right: 0, bottom: 70 }} accent={{ terminal: P.neonHi }} />
      <Cap lines={["Zero credentials touched."]} start={2164} end={2240} inF={10} outF={8} size={72} style={{ left: 0, right: 0, bottom: 70 }} accent={{ Zero: P.iris }} />
      <Hairline />
      <Finale />
    </>
  );
};

/** f660: Enter fires a full-width hairline sweep along the chat box. */
const Hairline: React.FC = () => {
  const f = useCurrentFrame();
  if (f < 660 || f > 710) return null;
  const y = 540 + slabToScreen(usePose(660), 0.5, 0.795).y;
  const sweep = prog(f, 660, 678, E.expoOut);
  const fade = 1 - prog(f, 678, 706, E.expoSoft);
  return (
    <div style={{ position: "absolute", left: 0, top: y - 1, width: 1920, height: 2, clipPath: `inset(0 ${100 - sweep * 100}% 0 0)`, opacity: fade,
      background: `linear-gradient(90deg, transparent, ${P.snow} 30%, ${P.snow} 70%, transparent)`, boxShadow: `0 0 18px ${P.iris}` }} />
  );
};

const Finale: React.FC = () => {
  const f = useCurrentFrame();
  if (f < 2250) return null;
  const hair = prog(f, 2306, 2322, E.expoSoft);
  const glow = prog(f, 2250, 2330, E.expoSoft);
  const bt = (f - 2250) / 26;
  return (
    <>
      {bt >= 0 && bt < 1.4 && (
        <div style={{ position: "absolute", left: 960 - 700, top: 390 - 700, width: 1400, height: 1400, borderRadius: 700,
          transform: `scale(${0.15 + 0.85 * E.expoOut(clamp01(bt))})`, opacity: 0.85 * (1 - E.expoOut(clamp01(bt * 0.85))),
          background: `radial-gradient(circle, ${P.snow} 0%, ${P.snow}99 18%, ${P.iris}44 45%, ${P.iris}00 70%)` }} />
      )}
      <div style={{ position: "absolute", left: 0, top: 0, right: 0, height: 1080, opacity: glow * (0.85 + 0.15 * Math.sin((f / 60) * 1.6)),
        background: `radial-gradient(ellipse 360px 330px at 960px 355px, ${P.iris}33, transparent 70%), radial-gradient(ellipse 420px 300px at 800px 355px, ${P.opus}2e, transparent 75%), radial-gradient(ellipse 420px 300px at 1120px 355px, ${P.neon}2e, transparent 75%)` }} />
      <Cap lines={["Big Brain"]} start={2288} end={9999} size={112} weight={700} style={{ left: 0, right: 0, top: 640 }}
        accent={{ Big: `linear-gradient(95deg, ${P.opusHi}, ${P.opus} 20%, ${P.iris})`, Brain: `linear-gradient(95deg, ${P.iris}, ${P.neonHi})` }} />
      <div style={{ position: "absolute", left: 960 - 360, top: 782, width: 720, height: 1, opacity: hair,
        background: `linear-gradient(90deg, transparent, ${P.iris}, ${P.snow}, ${P.iris}, transparent)`, transform: `scaleX(${0.4 + 0.6 * hair})` }} />
      <Cap lines={["Two minds. One brain."]} start={2322} end={9999} size={64} style={{ left: 0, right: 0, top: 812 }} />
      <Cap lines={["Claude Opus × Gemini Neon · Rust + Ratatui"]} start={2342} end={9999} size={28} weight={500} color="rgba(245,244,250,0.6)" tracking={0.01} style={{ left: 0, right: 0, top: 910 }} />
    </>
  );
};

export const Reel: React.FC = () => {
  const f = useCurrentFrame();
  const mb = MB_WINDOWS.find(([a, b]) => f >= a && f <= b);
  const black = prog(f, 2475, 2520, E.sineInOut);
  return (
    <AbsoluteFill style={{ background: P.void }}>
      {mb ? (
        <CameraMotionBlur samples={mb[2]} shutterAngle={mb[3]}>
          <Scene />
        </CameraMotionBlur>
      ) : (
        <Scene />
      )}
      <Captions />
      {black > 0 && <AbsoluteFill style={{ background: P.void, opacity: black }} />}
      <Audio src={staticFile("audio/soundtrack.wav")} />
    </AbsoluteFill>
  );
};
