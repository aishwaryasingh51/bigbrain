# Big Brain TUI — Visual Identity Specification

> **Status:** Approved Final Direction (Stylised 2×4 Unicode Braille Cortex)
> **Architecture & Milestones:** [./SPEC.md](./SPEC.md)
> **Interactive Prototypes & PNGs:** [./mockups/](./mockups/)

---

## 1. Overview & Visual Principles

The Big Brain TUI presents two collaborating AI hemispheres (**Opus** and **Neon**) as a single, unified, atmospheric terminal experience.

- **Subtle & Atmospheric:** Deep obsidian canvas (`#0B0A10`) with soft radial hemisphere glows and whisper-quiet glows. Never noisy, never garish.
- **OpenCode-Style Single Chat:** The user interacts with one unified "we" voice in a spacious ~88-column thread, rather than two competing chat panes.
- **Herdr-Native, Not Herdr-Exclusive:** Feels native inside Herdr (inherits host theme surfaces, supports `^p` to peek real side-by-side Herdr panes), while running cleanly standalone in any modern terminal via PTYs and a built-in split overlay.
- **Live 60fps Prototypes:** All three core states are implemented as 60fps terminal-cell canvas prototypes in [./mockups/](./mockups/) (`mockup-1-idle.html`, `mockup-2-thinking.html`, `mockup-3-answering.html`) powered by `brain-tui.js`.

---

## 2. Mockup Gallery

| State | Preview | Description |
| :--- | :---: | :--- |
| **Idle / Landing** | ![Idle](./mockups/mockup-1-idle.png) | Full 44×20 Braille hero brain with slow breathing, crowning `Big Brain` wordmark, quiet flanking status wings, and centered prompt box. |
| **Thinking / Collaborating** | ![Thinking](./mockups/mockup-2-thinking.png) | Luminous wave traveling along gyri folds, corpus callosum spark crossing the midline, 3 organic Braille nerve axons with glowing tips, and pinned prompt strip. |
| **Answering / Active Chat** | ![Answering](./mockups/mockup-3-answering.png) | Smoothly collapsed 18×5 compact Braille header, spacious ~88-col unified thread with orange-to-blue accent rail, and collapsed disagreement/attribution chip. |

> **Note:** Open `mockup-1-idle.html`, `mockup-2-thinking.html`, or `mockup-3-answering.html` in any browser to view the live 60fps animations.

---

## 3. Palette & Theme Inheritance

### Core Hex Tokens (from `brain-tui.js`)

| Token | Hex | RGB | Role |
| :--- | :--- | :--- | :--- |
| `BG` | `#0B0A10` | `(11, 10, 16)` | Primary Obsidian canvas background |
| `chromeBar` | `#111018` | `(17, 16, 24)` | Herdr-style top window bar |
| `fill` | `#12101A` | `(18, 16, 26)` | Input box & container fill |
| `card` | `#161422` | `(22, 20, 34)` | Pinned prompt strip, user bubble, collapsed footer card |
| `border` | `#2B2738` | `(43, 39, 56)` | Default 1px box borders & subtle dividers |
| `PLUM` | `#191421` | `(25, 20, 33)` | Base unlit brain tissue cell fill |
| `PLUM2` | `#201A2A` | `(32, 26, 42)` | Midtone brain tissue cell fill |
| `FISS` | `#07060B` | `(7, 6, 11)` | Deep midline longitudinal fissure shadow |
| `text` | `#E6DEEA` | `(230, 222, 234)` | Primary body & prompt text |
| `bone` | `#ECE4EE` | `(236, 228, 238)` | High-emphasis headings & bullet titles |
| `key` | `#7A7490` | `(122, 116, 144)` | Footer keybind labels |
| `muted` | `#5C566E` | `(92, 86, 110)` | Input placeholders & secondary labels |
| `faint` | `#4D475C` | `(77, 71, 92)` | Footer descriptions & separators |

### Quota-Pool Accent Ramps & Semantic Tones

| Pool / Role | Core Hex | Highlight Hex | Crest / Deep Hex | Wordmark Hex |
| :--- | :--- | :--- | :--- | :--- |
| **Claude (Left / Opus)** | `#E07A5F` | `#F4A382` | `#4A241C` | `#F09372` |
| **Gemini (Right / Neon)** | `#6CB4EE` | `#9CD4FF` | `#1A334B` | `#7EC4FA` |
| **Third Pool (Limbs / Sync)** | `#B4A0E5` (`iris`) | — | — | — |
| **Warning / Disagreement Spark** | `#F4C86E` | — | — | — |

### Opacity & Alpha Tiers
- **Live action (Line 1):** `1.0` (bold) in Thinking, `0.8` in Idle.
- **Fading trace (Line 2):** `0.38`–`0.40`.
- **Body prose:** `0.78` of `text`.
- **Ambient particles:** `0.26`–`0.32` max alpha, suppressed inside brain bounding cells (`noP`).
- No side edge strips (removed 2026-12-07: they render as blocky bars in real terminals).

### Herdr Theme Inheritance
When launched inside Herdr, the TUI reads the **host Herdr theme JSON** for surface (`BG`, `fill`, `card`, `border`) and text hierarchy (`text`, `muted`, `faint`) tokens so it blends seamlessly with the user's terminal theme, while **preserving the three semantic hemisphere/pool hues** (terracotta-orange, ice-blue, iris-lavender).

---

## 4. Anatomical Brain Construction (Stylised 2×4 Unicode Braille)

### Dual-Layer Terminal Technique
1. **Smooth 3D Dome-Shaded Cell Fill:** Each terminal cell computes coverage (`cCov`), chamfer distance-to-edge (`cDn`), and Lambertian-style dome shading (`lam`) to set a smooth per-cell background color. **Zero pixel noise and zero checkerboard dithering.**
2. **Explicit Anatomical Cubic Bezier Gyri:** Crisp Unicode Braille (`U+2800..U+28FF`, 2×4 sub-pixels per cell) rasterizes outer contours, anatomical boundaries, and explicit cubic Bezier gyri/sulci paths.

### Dimensions
- **Hero Brain (Idle & Thinking):** `44 × 20` cells (`88 × 80` Braille sub-pixels).
- **Compact Header Brain (Answering):** `18 × 5` cells (`36 × 20` Braille sub-pixels), 3 crisp S-curved folds per lobe.

### Anatomical Landmarks
- **Cerebral Hemispheres:** Plump, scalloped outer contour (~1.22× wider than tall) with a crisp dark 2-subpixel midline longitudinal fissure and subtle top crown V-notch.
- **Gyri & Sulci:** 15 explicit cubic Bezier curves per hemisphere (superior frontal S-hooks, central/Sylvian sulci, secondary Y-branches) with subtle organic asymmetry. **Concentric rings and random noise are explicitly banned.**
- **Cerebellum:** Snugly tucked flush under the inferior temporal bases (zero floating gap) with 5 parallel horizontal folia arcs per side.
- **Brainstem:** Rounded pons at the central inferior junction tapering smoothly into the medulla, with 2 faint horizontal pontine curves and 2 vertical medulla fiber lines.
- **Idle Wordmark:** Sleek monospace `Big` (terracotta `#F4A382`→`#F09372`) / `Brain` (ice-blue `#9CD4FF`→`#7EC4FA`) lifted to crown the upper hemispheres, backed by a soft dark radial halo that attenuates underlying Braille dots to ~15% at the center so title and folds never clash.

---

## 5. Motion & Animation Spec (Ratatui + `tachyonfx` at 60fps)

- **Idle Breathing:** Slow sinusoidal dome + rim glow (~30–35% modulation at `sin(t * 1.1)`), paired with faint ambient cell halos and drifting sub-pixel particles outside the brain silhouette.
- **Thinking Fold Pulse:** A luminous wave (`sin(au * 7.0 - time * 2.6)^2.2`) travels smoothly **along** the Braille gyri folds outward from the midline fissure, accompanied by subtle per-cell radial background bloom across the left/right canvas.
- **Midline Corpus Callosum Spark:** A directional Braille arc (`[[80, 12.6], [75, 9.1], [61, 9.1], [56, 12.6]]`) crossing the central fissure left→right or right→left with a bright `✦` flash and a bare whisper micro-tag floating above the crown (no pill box).
- **Disagreement / Tension Shimmer:** Opposing warm|cool dual-tone shimmer along the midline cleft when hemispheres challenge each other.
- **Organic Braille Nerve Axons:** Graceful cubic Bezier filaments descending from the brainstem with secondary dendrite wisps, glowing tip bulbs (`◉`), colored by quota pool (orange for Claude, blue for Gemini, iris for third-pool).
- **Limb Completion & Retraction:** A bright return impulse travels **up** the axon into the brainstem; the tip shifts `◉` → `✦ ✓` and smoothly retracts into the stem.

---

## 6. Adaptive Stage (State Transitions)

1. **Idle / Landing:** Full 44×20 hero brain, crowning `Big Brain` wordmark, quiet 2-line flanking wings, centered 78-col prompt box.
2. **Thinking / Collaborating:** Pinned prompt strip at top, tucked `◐ Big Brain` wordmark top-right, full hero brain with fold pulse + midline spark + descending nerve axons, and gleaming top-border prompt box.
3. **Answering / Active Conversation:** Smooth collapse from the 20-row hero brain to the 5-row compact Braille mini-cortex header flanked by single-line synced dots (`● Opus · synced` / `● Neon · synced`), and a spacious ~88-col OpenCode thread with a delicate 1-col orange-to-blue vertical accent rail (`▎`) and pure unified "we" prose.
4. **Manual Toggle:** Press `^b` at any time to expand or collapse the cortex.

---

## 7. UI Component Rules

- **Flanking Status Wings:** Always flanking left & right of the brain (never stacked underneath). Max 2 lines per hemisphere: Line 1 = live action at 100% (bold), Line 2 = fading trace at ~38%, ellipsis-truncated to preserve clean outer margins.
- **Limb Labels:** The newest or focused limb shows a compact label (`◉ model · short job (elapsed)`). Other active limbs show only their glowing tip + faint model whisper (`◉ haiku`, `✦ flash-lite ✓`); full job details are revealed on hover or `Tab`. Cap simultaneously drawn axons at **5** across the brainstem fan; if more limbs run concurrently, summarize the remainder with a subtle stem badge (e.g. `+4`) so branches never tangle.
- **Disagreement & Attribution Chip:** A sleek collapsed card directly below the unified answer that **explicitly names what we split on** alongside compact attribution (keeping the answer body pure unified voice), e.g.:
  `⚡ 1 disagreement · Stack choice (Ratatui vs OpenTUI) · Opus (arch) + Neon (ToS & UI)   [Tab to expand]`
  Expanding reveals both halves' reasoning cleanly side-by-side (or stacked on narrow screens). When there is `0` disagreement, show a quiet optional collapsed attribution strip or omit until `Tab`.
- **Inline Approvals Bar:** User-required confirmations (pushes, deletes, destructive/sensitive actions) dock calmly right above the chat box showing the requesting hemisphere, exact command preview, and 1-key controls (`[Alt+A] Approve  [Alt+D] Deny  [Alt+P] Peek raw pane` or `Esc` to focus bar first) — never stranding the user in hidden panes.

- **Stand-In / Fallback Mode Cue:** When the right hemisphere falls back to a Claude stand-in, shift the right hemisphere's ice-blue glow toward muted amber-slate and display a quiet right-wing notice (`◐ stand-in · weaker blind-spot check`) so the degraded second-opinion state is unmistakable at a glance.

---

## 8. Keybinds Table

| Keybind | Action |
| :--- | :--- |
| `Enter` | Send prompt (Idle/Answering) or steer mid-think (Thinking) |
| `Shift+Enter` | Insert newline in prompt box |
| `Tab` | Expand/collapse disagreement split or cycle limb details |
| `^p` | Peek raw panes (opens real side-by-side Herdr panes in Herdr, or built-in split overlay standalone) |
| `^b` | Toggle full hero cortex vs compact header |
| `Alt+A` / `Alt+D` / `Alt+P` (or `Esc` then `A`/`D`/`P`) | Approve / Deny / Peek raw pane (when Inline Approvals Bar is active) — prevents accidental typing triggers |
| `^c` | Cancel / interrupt active generation |
| `?` | Toggle help overlay |

---

## 9. Minimum Terminal Sizes & Graceful Fallbacks

### Size Breakpoints

| Tier | Terminal Size | Layout Behavior |
| :--- | :--- | :--- |
| **Full Hero** | `≥ 116 × 36` | Full 44×20 hero brain, flanking wings, full axon spread, 78–92 col chat. |
| **Compact Hero** | `96–115 × 28–35` | Scaled hero brain, tighter flanking wings, compact margins (fits a compact laptop screen, e.g. 13-inch). |
| **Compact Header Only** | `80–95 × 22–27` | Starts directly in 18×5 compact Braille header + full-width chat. |
| **Ultra-Narrow Minimal** | `< 80 cols` or `< 22 rows` | Single-row `● Opus  ◐  Neon ●` header + full-width chatbox. Never clips or panics. |

### Color, Motion & Glyph Fallbacks
- **24-bit Truecolor:** Full radial blooms, smooth fold gradients, and per-cell dome shading.
- **256-color:** Mapped to nearest palette indices; flat obsidian background (`#0B0A10`) with no low-alpha radial cell tints.
- **16-color / `NO_COLOR`:** Clean monochrome Braille outlines with bold/dim semantic hierarchy.
- **Motion (`REDUCE_MOTION=1` / `--static` / slow SSH):** Event-driven redraws only; disables the 60fps animation loop.
- **Glyphs (`--ascii`):** Clean ASCII fallback for terminals or fonts lacking Unicode Braille (`U+2800..U+28FF`).
