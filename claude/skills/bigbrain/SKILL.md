---
name: bigbrain
description: Big Brain mode. Opus (Claude) and Neon (Gemini, agy in the pane to the right) work as one brain whose rules live in ~/.config/bigbrain/BIGBRAIN.md. Use when the user runs /bigbrain mid-session or asks to turn Big Brain on/off; a session started with `bigbrain` already has BIGBRAIN.md loaded and needs no skill.
---

# Big Brain mode

All Big Brain rules live in one file, `~/.config/bigbrain/BIGBRAIN.md`, which
Opus and Neon both load at launch. This skill only switches the mode.

- **Already on** (started with `bigbrain`, or the session context says Big
  Brain mode is ON): BIGBRAIN.md is already in context. Do nothing here.
- **Turn on mid-session** (`/bigbrain`): run `bigbrain-neon on`, then read
  `~/.config/bigbrain/BIGBRAIN.md` and follow it. Neon opens on the right
  with the same file loaded (`agy --agent bigbrain`). Don't send it an intro.
- **Turn off:** `bigbrain off` (or `bigbrain-neon off`) closes Neon's pane.
- Needs Herdr (`$HC_TERMINAL_ID` set). Outside Herdr, say so.
- To change how Big Brain works, edit BIGBRAIN.md only, then sync the repo.
