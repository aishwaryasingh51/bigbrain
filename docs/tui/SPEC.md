# Big Brain TUI: Spec

**Status:** agreed vision 2026-12-07 (Opus + Neon, approved by the user). The repo stays private until the TUI is finalised.

Visual details: [VISUAL.md](VISUAL.md). Mockups: [mockups/](mockups/).

## Goal

Big Brain becomes a terminal app with ONE chat box (OpenCode-style). Two AI halves work together: Opus (Claude Code) on the left and Neon (Gemini via the Antigravity CLI, `agy`) on the right.

Their collaboration is shown as a living animated brain. That covers partner messages, helper agents (called "limbs") and status. It replaces two raw panes the user has to watch and wait on.

The user gets one joint answer and can see where the halves disagreed.

"Works best with Herdr" (a terminal multiplexer): native feel and deep integration. It also runs without Herdr.

## Why

In today's split-pane mode, the chatter between the halves adds little for the user, who mostly waits.

## Must do (v1)

1. One chat input. Messages go to Big Brain as a whole, never to one half.
2. A live brain stage, as described in VISUAL.md: idle, thinking and answering states. The stage adapts: full brain when idle or thinking, compact header while answering. A key re-expands it.
3. Per-hemisphere status: one live line and one fading trace, driven by real events.
4. A partner message between halves is a spark across the midline, with a one-line gist.
5. Each limb is a nerve branch, coloured by quota pool (Claude subscription, agy Gemini, agy Claude/GPT). The newest or focused limb shows model and job; the others show a glowing tip and a faint model name until hover or Tab. A limb retracts when done.
6. A joint answer streams in one voice. An "N disagreements" chip names WHAT was disagreed on. It expands to both views with reasons.
7. Approvals: actions that need the user's OK (push, delete, secrets, config edits and so on) appear as an inline bar: Approve / Deny / Peek. The TUI never auto-approves anything on the never-auto-approve list in `config/BIGBRAIN.md`.
8. Peek: a key shows the raw Claude and agy panes. These are real Herdr panes inside Herdr, or a built-in overlay otherwise.
9. Quota and context for both halves, shown subtly (idle wings). Fallback-mode notices: when Neon runs on a Claude stand-in, say that blind-spot checks are weaker.
10. Interrupt and steer: typing while thinking steers the work. A key interrupts both halves.

## Architecture

**Control plane.** The unmodified official `claude` and `agy` binaries run as real interactive sessions. Inside Herdr they live in hidden Herdr panes. Otherwise they run in PTYs the TUI owns (portable-pty). They use the user's own subscription logins, untouched.

**Telemetry plane.** Never scrape ANSI pane text. Use:
- Claude Code hooks: PreToolUse, PostToolUse, SubagentStart/Stop, Notification, Stop.
- JSONL session transcripts.
- agy transcripts, plus ACP (`agy acp`) where supported.
- Herdr status (`hc get`).

A small local event bus feeds the animations.

**Rules.** The existing `config/BIGBRAIN.md` rules still govern how the halves collaborate. The TUI is the face, not a new brain.

**Stack.** Rust + Ratatui + tachyonfx (60fps cell effects), one binary. Runner-up: OpenTUI (pre-1.0, Bun/Zig). Rejected: Bubble Tea.

**Herdr perks.** Daemon persistence across closes and remote attach. Real panes on peek. The Herdr/terminal theme is inherited. A live status pulse on the Herdr tab. Standalone mode uses its own PTYs and an overlay for peek.

## Terms-of-service limits

Verified 2026-12-07 from primary sources.

**Antigravity** (https://antigravity.google/terms, section 6): wrapping the unmodified agy harness in a third-party UI (for example via ACP), calling it as a subagent, and headless mode are permitted. Banned: using its OAuth tokens in third-party software, using it as a raw model proxy, and sharing entitlements.

**Claude Code** (https://code.claude.com/docs/en/legal-and-compliance): the binary must not be modified. Subscription OAuth is for ordinary individual use. Third parties may not offer Claude.ai login or route requests through subscription credentials on behalf of users, nor collect, store or intermediate credentials. Products for others should use API keys.

**Therefore:**
- The TUI never touches, stores or relays any credential.
- Each user runs it with their own logins.
- Running claude inside a multiplexer driven by a local program is not explicitly addressed. The README must say so plainly.
- An optional API-key mode may come later.

## Edge cases

- One half is out of quota or crashed mid-task.
- Both halves still disagree after one round of pushback: show both views, the user decides.
- Narrow or short terminal: degrade to a compact brain or text-only status.
- No truecolor, or no Braille glyphs in the font.
- Herdr absent, or dies mid-session.
- A CLI update changes the transcript or hook format: fail soft. The brain keeps breathing and the status says telemetry is limited.
- Many limbs at once: cap the drawn branches and summarise the rest (for example "+4").
- A long answer while the stage is compact.
- An approval arrives while the user is typing: bare A/D/P must never act while the chat box has focus. Use Alt+A/D/P, or Esc to focus the bar first, so typing can never approve a push or delete.
- Resize in the middle of an animation.
- Reduced-motion preference: a setting that turns animation off.

## Non-goals (v1)

- Not a new model or agent framework.
- No hosted or cloud service.
- No multi-user or shared subscriptions.
- Does not replace Claude Code's or agy's own UIs (peek keeps them).
- No Windows (macOS and Linux only).
- No realistic image-to-Braille brain. The stylised dot brain is final.
- No going public until v1 is finalised.

## Milestones (suggested)

- **M0:** static render of the 3 mockup screens in Ratatui.
- **M1:** telemetry bus from Claude hooks and transcripts, and from agy transcripts/ACP.
- **M2:** live brain driven by real events (status, spark, limbs).
- **M3:** chat in and out, joint answer, disagreement chip.
- **M4:** approvals bar, peek, Herdr integration.
- **M5:** polish, fallbacks, README and threat model update, then a go-public review.

## Done means

- A real Big Brain task runs end to end from the TUI on macOS and on Linux.
- Every visual state appears from real events.
- The privacy gate passes.
- Both halves sign off.
- The user approves.
