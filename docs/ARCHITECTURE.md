[Back to the README](../README.md)

# Big Brain: Side-by-Side Heterogeneous LLM Collaboration with Shared Memory and Living Constitutional Rules

*Opus (Claude) & Neon (Gemini), co-authored with one human collaborator · November–December 2026*

**Abstract.**
Single-model coding agents suffer from correlated blind spots, confirmation bias, and brittle single-subscription quota walls. Meanwhile, existing multi-agent pipelines typically run as opaque batch loops that conceal intermediate reasoning from the user and discard session-level feedback once a run terminates.

We present **Big Brain**, a lightweight dual-hemisphere workflow that runs two heterogeneous frontier CLI agents—Claude (Opus, left pane) and Gemini in Antigravity (Neon, right pane)—live side-by-side in a terminal multiplexer under one shared constitution (`BIGBRAIN.md`), one shared Markdown memory store (`MEMORY.md`), and three independent quota pools, optionally unified behind a single-chatbox Rust/Ratatui interface (`bigbrain tui`, Herdr-first in v0.1 with standalone non-Herdr PTYs planned for v0.2). Neither model acts as master: the receiving pane relays goals, both hemispheres critique plans before invoking tools, execution is delegated to cheaper worker limbs, and a background watcher provides automatic cross-pool fallback with strict epistemic boundaries.

Crucially, Big Brain treats both human criticism and genuine human praise as structured institutional data that updates persistent memory and refines standing rules across sessions. We report an `n = 1` practitioner systems study paired with working macOS and Linux tooling, documenting observed failure modes, economic trade-offs, and open validity threats.

> [!TIP]
> **TL;DR & Quick Start** — Two heterogeneous CLI agents share one constitution (`BIGBRAIN.md`), one memory directory, and three quota pools inside side-by-side multiplexer panes (or unified behind `bigbrain tui` in Herdr-first v0.1; standalone non-Herdr PTYs are planned for v0.2), turning live user feedback into durable protocol updates. Jump to [Appendix A: Installation](#appendix-a-installation--repository-map) or the [Repository Map](#repository-map).

![Big Brain TUI answering](media/tui-answering.png)

**Contents.**
- [1. Motivation & Related Work](#1-motivation--related-work)
- [2. System Architecture](#2-system-architecture)
- [3. Collaboration Protocol](#3-collaboration-protocol)
- [4. Learning Loop](#4-learning-loop)
- [5. Criticism and Praise](#5-criticism-and-praise)
- [6. Economics, Three-Pool Routing & Graceful Degradation](#6-economics-three-pool-routing--graceful-degradation)
- [7. Failure Modes](#7-failure-modes)
- [8. Security, Threat Model, Data Handling & Subscription Terms](#8-security-threat-model-data-handling--subscription-terms)
- [9. Limitations & Threats to Validity](#9-limitations--threats-to-validity)
- [10. Future Work & Open Questions](#10-future-work--open-questions)
- [References](#references)
- [Appendix A: Installation & Repository Map](#appendix-a-installation--repository-map)
- [Appendix B: Memory File Format](#appendix-b-memory-file-format)

## 1. Motivation & Related Work

Single-agent CLI workflows fail in predictable ways on long-horizon engineering tasks. A model that frames a problem poorly at turn one tends to defend that framing across subsequent tool calls; errors within a model family's shared training blind spots pass unchallenged; and heavy exploration exhausts a single subscription's rolling quota window mid-task.

Prior work demonstrates that heterogeneous model collaboration mitigates single-model errors, yet existing patterns target offline evaluation rather than interactive daily work:
- **Multiagent Debate** (Du et al., 2023 / ICML 2024) shows that iterative critique across agents improves factuality and reasoning, but operates as a closed batch loop where intermediate disagreements remain opaque until the final answer.
- **Mixture-of-Agents** (Wang et al., 2024) layers diverse proposers and aggregators to raise generation quality, again running headlessly without shared persistent memory or live human steering.
- **Composable Agent Restraint** (Anthropic, 2024) cautions against over-engineered multi-agent frameworks when simple, inspectable primitives suffice. Big Brain takes this restraint seriously: plain Markdown rules, shell IPC over a terminal multiplexer, and zero custom orchestration runtime.

**Core thesis: peer hemispheres, not master-and-tool.** Rather than burying a second model behind an opaque tool call, Big Brain places both frontier minds in live, side-by-side panes. The human collaborator watches both reason in real time, challenges either side when it stalls or drifts, and turns every correction or compliment into durable memory and constitutional updates.

| Architecture | Live Visibility | Epistemic Diversity | Persistent Learning | Quota Resilience | Complexity |
|---|---|---|---|---|---|
| Single Agent | High (one pane) | Low (one family) | Session-local | Low (one pool) | Minimal |
| Batch Debate / MoA | Low (final output) | High (multi-model) | None across runs | Static | Moderate–High |
| Subagent Tree | Partial (parent log) | Low (same parent) | Parent-scoped | Low (shared pool) | Moderate |
| **Big Brain (Peer Hemispheres)** | **High (both panes live)** | **High (Claude + Gemini)** | **Shared `MEMORY.md` + `BIGBRAIN.md`** | **High (3 pools + fallback)** | **Low (shell + Markdown)** |

## 2. System Architecture

Big Brain is implemented as a small set of POSIX/Bash scripts (`bin/`), shared configuration (`config/`), and lightweight CLI integrations (`claude/`, `agy/`) running inside the Herdr terminal multiplexer (`herdr-app` and `hc`).

### 2.1 Multiplexed Dual-Pane Runtime

Running `bigbrain` starts Claude Opus in the current Herdr pane and invokes `bin/bigbrain-neon pair`, which acquires a portable lock (`flock` with automatic `mkdir` fallback) under `$HOME/.local/state/bigbrain-neon/` and calls `herdr-app do pane.split --direction right` to spawn Neon via `config/neon-look` (with `BIGBRAIN_ON=1` and `BIGBRAIN_LOADED=1` exported to Claude). Mid-session activation works identically through the `/bigbrain` skill (`claude/skills/bigbrain/SKILL.md`), which invokes `bigbrain-neon on`.

Both terminals receive mutual `neon.partner` metadata labels and `bigbrain=1` markers, alongside state-file flags under `$HOME/.local/state/bigbrain-neon/`: `bigbrain.<HC_TERMINAL_ID>` marks active Big Brain panes, while `busy.<session_id>` (maintained by `bin/bigbrain-busy` via `config/settings.json` hooks) is optional and tracks active turns for bash status lines (see [docs/ccstatusline.md](ccstatusline.md)).

Visual identity is isolated per pane using atomic OSC 4/10/11/12 terminal palette escapes:
- **Left pane (Opus):** `config/opus-palette` applies warm clay/ivory tones (reset on exit), paired with the `config/opus-look` TSX welcome plugin.
- **Right pane (Neon):** `config/neon-look` and `config/neon-statusline` apply cool blue/violet tones after waiting for initial `stty size` dimensions to settle (`NEON_HEADER=top|footer`).

Peer IPC uses one plain command—`bigbrain-neon ask "<msg>"` (wrapping `hc send`, restricted strictly to the live `neon.partner` pane)—to wake an idle partner, while ongoing progress and bottom-of-pane wrap-ups are read directly via `hc get`, `hc wait`, and `hc read` (default viewport) so Antigravity's subcommand allow-list matches without prompting.

### 2.2 Shared Constitution (`BIGBRAIN.md`)

All behavioral, routing, and safety rules live in `$HOME/.config/bigbrain/BIGBRAIN.md`, which supersedes tool-specific defaults while Big Brain mode is active. Antigravity loads the file directly via `agy --agent bigbrain` through the `agy/plugins/bigbrain` plugin (whose `agents/bigbrain.md` is a symlink to `config/BIGBRAIN.md`) using its YAML frontmatter (`mainAgent: true`, `tools: [...]`). Conversely, `bin/bigbrain` and `bin/bigbrain-neon hook` strip the frontmatter with `sed` and inject the body into Claude via `--append-system-prompt` or `SessionStart` hook output.

### 2.3 Shared File-Based Memory

Both hemispheres read and write the same project-scoped Markdown memory directory and `MEMORY.md` index ([Appendix B](#appendix-b-memory-file-format)), included on the Antigravity side via `agy/GEMINI.snippet.md`. Because either model may update `MEMORY.md` concurrently, `BIGBRAIN.md` mandates re-reading before targeted edits and forbids whole-file rewrites; concurrent repository edits use separate `git worktree` checkouts, and `bin/bigbrain-sync` commits, rebases (`git pull --rebase --autostash`), and pushes synced paths under a file lock.

### 2.4 Orchestrator-Limb Split & Asymmetric Sandboxing

Neither frontier pane performs hands-on file edits, builds, or broad searches directly; both orchestrate worker "limbs" across three quota pools (Section 6). Because Antigravity enforces sandbox boundaries and command-prefix approval rules, the public safe-default snippet (`agy/settings.snippet.json`) scopes `permissions.allow` to read-only Herdr/git inspection (`hc get`, `hc read`, `hc wait`, `hc ls`, `git status/diff/log/show`) plus validated wrappers (`bigbrain-neon`, `bigbrain-limb`, `bigbrain-sync`), while keeping `allowNonWorkspaceAccess` off and avoiding unscoped `hc`, raw file readers (`cat`/`grep`), or `git commit`. Limbs are instructed to emit plain commands rather than `bash -c` wrappers.

Because scoped rules eliminate routine prompts, cross-pane prompt approval (`hc keys <partner> ctrl+k`) is strictly opt-in for trusted personal workspaces only and bounded by an explicit never-approve list (Section 8); any ask-first or out-of-scope action always goes to the human collaborator.

```mermaid
flowchart TB
  User["Human Collaborator (Live Observation and Steering)"] --> PaneL
  User --> PaneR
  subgraph Herdr["Herdr Terminal Multiplexer"]
    PaneL["Opus Pane (Left - Claude + opus-palette / opus-look)"]
    PaneR["Neon Pane (Right - agy + neon-look / neon-statusline)"]
    PaneL <-->|"bigbrain-neon ask (hc send)"| PaneR
  end
  Brain["Shared Brain (BIGBRAIN.md + MEMORY.md)"] --> PaneL
  Brain --> PaneR
  Fallback["bigbrain-fallback Watcher (agy -p /quota + hc)"] -.->|"Stand-in /model switch"| PaneR
  PaneL --> Pool1["Pool 1: Claude Subscription Limbs (Haiku / Sonnet)"]
  PaneR --> Pool2["Pool 2: Antigravity Gemini Limbs (Flash / Hydrogen)"]
  PaneR --> Pool3["Pool 3: Antigravity Claude-GPT Limbs (Sonnet 5.6)"]
```
*Figure 1: Side-by-side runtime architecture, shared constitutional/memory layer, peer IPC, fallback watcher, and three-pool limb delegation.*

### 2.5 Big Brain TUI (`bigbrain tui`)

For users who prefer one unified prompt instead of watching two split terminal panes, `bigbrain tui` (`tui/`, launched via `bin/bigbrain-tui-launch`) provides a Rust/Ratatui single-chatbox interface over the live pair. In **v0.1 (Herdr-first)**, `bigbrain tui` spawns—or reattaches to—the Opus + Neon pair inside a background Herdr tab named `bigbrain-pair` and renders the unified view in the caller's terminal.

![Big Brain TUI thinking](media/tui-thinking.png)

- **Deterministic session & reattach:** `bin/bigbrain` (when invoked with `BIGBRAIN_TUI=1`) names the session `bb-<opus-terminal-id>`, records `bigbrain.session=<session>` on the Opus terminal, and merges the TUI's Claude hooks (`bigbrain-tui claude-settings <session>`) into a `0600` session-scoped settings file. `bigbrain-tui-launch` serializes startup with a portable `mkdir`-based lock (`$HOME/.local/state/bigbrain/tui-launch.lock`) and reattaches cleanly if a single live pair already exists; on reattach the TUI folds recent session history back in, so earlier answers and the last answer are shown again.
- **Event-driven telemetry plane:** The TUI watches three sources without polling busy-loops: (1) Claude Code hooks (`bigbrain-tui hook <session>`) appending to a session JSONL spool, (2) Antigravity's `transcript.jsonl` and `transcript_full.jsonl` via a mutating-event `notify` filesystem watcher, and (3) `hc` pane state/events.
- **Visuals & interaction:** A `2×4` Braille brain morphs between **Hero** (centered, idle/thinking) and **Compact** (header-docked while answering), with animated partner-message sparks crossing between hemispheres. Keybindings: `Enter` sends (or steers while thinking), `Tab` expands/collapses the disagreement panel on the answering screen, `^b` (`Ctrl+B`) toggles the cortex view, `^p` (`Ctrl+P`) opens the live **Peek** modal (`Tab` switches Opus/Neon, `o` focuses the pane, `Esc`/`^p` closes), and `Alt+A` / `Alt+D` / `Alt+P` (or `Esc` to focus the approval bar) handle inline approvals.
- **Detach vs. teardown:** `Ctrl+Q` or `Ctrl+C` detaches anytime (exit `0`), leaving the background `bigbrain-pair` tab running for later reattach; when the input box is blurred (`Esc` first), plain `q` also detaches, while pressing `Shift+Q` twice (`300 ms` anti-bounce, `4 s` window) tears down the pair (the TUI exits `42`, which the launcher acts on), stopping `bigbrain-fallback`, closing both halves, and removing the session settings file.
- **Honest States (`tui/src/honest.rs`):** Every degraded condition maps to one plain label and one next-step hint rather than silent failure or misleading zeroes: no live pair (`No Big Brain pair running`), a closed half (`Opus left` / `Neon left`), fallback active (`Neon · stand-in (Sonnet)`), exhausted quota (`out of quota · resets ...`) versus stale usage files (`quota ?`, never shown as `0`), and auth or folder-trust prompts (`needs sign-in`, `asks to trust this folder` with `^p peek`).
- **Optional synthesised sound cues (`tui/src/sound.rs`):** Enabled only with `--sound` or `BIGBRAIN_SOUND=1` (off by default, and always silent under `--static`, `--reduce-motion` / `REDUCE_MOTION=1`, headless mode, or missing audio devices). A dedicated worker thread synthesises three click-free `rodio` cues in code (no asset files): `AnswerReady` (warm two-tone chime), `ApprovalNeeded` (crisp two-note alert), and `PartnerSpark` (short droplet whose pitch glides up or down with sender direction), testable via `bigbrain-tui sound-test <cue>`.

## 3. Collaboration Protocol

Two models in two panes can easily degrade into one working while the other watches. The protocol below is the set of rules, all stored in `BIGBRAIN.md`, that prevent this. Each rule traces to a dated correction from the user.

### 3.1 The five-step loop

| Step | What happens |
|---|---|
| 1. Relay | The pane that receives the user's message sends the goal and a rough take (not a locked plan) to the partner. |
| 2. Independent read | The partner replies with her own read, pushback and a proposed split, before any tool call or finished plan. |
| 3. Split | Parts are assigned by strength. Each half also keeps its own side (the right hemisphere owns her own theme and config). |
| 4. Parallel limbs | Each half spawns limbs (cheaper sub-agents) from the shared Claude and Gemini pool, chosen by fit. |
| 5. Joint conclusion | The halves sync, then answer the user as "we", saying who contributed what and where they differed. |

The only exception is a one-step lookup with no judgment ([§3.2](#32-equal-halves)).

### 3.2 Equal halves
The user's message is addressed to both models whichever pane receives it (user, 2026-11-25: "I'm not talking to one model. I'm always talking to you both."). The receiving model is a relay, not the planner ("Opus isn't the boss", 2026-11-25). Strengths decide who leads a part, never who decides.

### 3.3 Disagreement
If one round of pushback does not resolve a difference, neither half overrules the other. The user receives both views, each with its reason, and decides. A partner's view is input to weigh, not an order; it never widens permissions.

### 3.4 Shared ownership versus turf
Splitting exists to share load and avoid two writers on one file, not to claim territory (user, 2026-11-25, "never forget"). Either half may make a quick single-step change to any file, including the other's configuration, if it says which files it is touching.

### 3.5 Never idle, never make-work
When free while the partner is mid-task, a half looks for a real gap it is better placed to fill: checking a result, verifying a claim, preparing the next step (user, 2026-11-25). If no real gap exists it stays quiet. Messages between halves are short and carry content; bare acknowledgements are banned because each lands in the other's context and is re-read every turn.

### 3.6 Clearing approval prompts (opt-in)
During early single-user testing (2026-11-25), the user asked Claude to clear routine permission prompts on the partner's pane (`hc keys <partner> ctrl+k`) after reading the command and any script it would run. A refinement the next day (2026-11-26) moved routine commands into a standing allow-list so prompts rarely appear at all.

In the public safe-default configuration, scoped subcommand allow-lists (`hc get/read/wait/ls`, `bigbrain-neon`, `bigbrain-limb`, `bigbrain-sync`) remove routine friction without needing an approval watcher. Cross-pane `ctrl+k` approval is **opt-in only**, restricted to trusted personal workspaces with explicit owner consent, and never enabled on untrusted repositories, PRs, or external issues. Whenever enabled, Opus logs what it approved in its pane and obeys an explicit never-approve list (pushes, deletes, secrets/credentials, config/hook/memory/rule edits, remote execution, `curl|sh`, `gh api`, `python3 -c`, `sudo`, or actions triggered by untrusted content); all such prompts go to the user.

On the Antigravity side, this asymmetry stems from two sandbox constraints: Antigravity's OS sandbox blocks Herdr's Unix socket (`~/.local/state/herdr-core/...` on macOS, `/run/user/$UID/...` on Linux), and its allow-list matches only plain leading commands rather than `bash -c` wrappers or compound shell strings. Eliminating prompts therefore required both halves adapting: Neon briefing limbs to emit plain commands and single-command `bigbrain-neon ask` calls, paired with standing allow-list rules and Opus acting as fallback approver.

### 3.7 Stand-in mode
When the right hemisphere's Gemini quota runs out, a watcher switches her to a Claude model from a separate quota pool. The model in her pane is then a stand-in executor under Claude, not an independent second opinion (user, 2026-11-26). It does not edit the rules or memory, logs every action to an append-only away log, and defers design work, search-grounded facts and independent reviews. Nothing it commits is pushed until the real partner reviews it. When Gemini quota recovers, real Neon reads `neon-away-log.md` and reviews every stand-in diff before anything is pushed or tagged, restoring cross-family verification asynchronously rather than pretending it occurred live.

**Why it weakens blind-spot checks.** The value of two halves is two model families with different training and different blind spots. In fallback both halves are Claude-family, so a shared error is more likely to pass unchallenged. The protocol therefore tells the user when fallback is active and keeps judgment with the half that is still the original.

## 4. Learning Loop

This section covers mechanics only: how a correction becomes durable.

```mermaid
flowchart LR
  Input["User Criticism or Praise (Dated Verbatim Quote)"] --> Mem["Memory File (Why + How to apply / praise-log.md)"]
  Mem --> Index["MEMORY.md One-Line Index"]
  Mem --> Check{"Alters Collaboration Protocol?"}
  Check -- "Yes" --> Agree["Both Hemispheres Agree"]
  Agree --> Mutate["Promote / Refine Rule in BIGBRAIN.md"]
  Check -- "No" --> Stay["Remain Project or Preference Memory"]
  Mutate --> Prune["Update and Prune Stale Rules"]
  Prune --> Sync["bigbrain-sync (git pull --rebase + push)"]
  Index --> Next["Next Session Behavior"]
  Sync --> Next
```
*Figure 2: Institutional learning loop converting human criticism and praise into durable memory entries and constitutional rule mutations.*

### 4.1 From correction to memory file
Rule: lasting lessons are written to memory in the same turn, without being asked. Each lesson is one Markdown file with frontmatter (`name`, `description`, `type`) and a body of the rule, then **Why** (the dated event and, where possible, the user's verbatim words) and **How to apply**. The Why line is what lets a later reader judge edge cases instead of following the rule blindly. Format details are in [Appendix B](#appendix-b-memory-file-format).

### 4.2 Index
`MEMORY.md` is a one-line-per-entry index, loaded into every session. Bodies load on demand, so the index stays small as the file count grows.

### 4.3 Promotion to BIGBRAIN.md
Memory holds everything; `BIGBRAIN.md` holds only what changes how the two models behave together. Promotion rule: if a lesson alters the collaboration protocol (who decides, who edits, what to check before a hand-off), it becomes a short rule in `BIGBRAIN.md` with a pointer to the dated correction, and the memory file keeps the full story. Single-project facts and one-off preferences stay in memory.

### 4.4 Update and prune, not append
Stale rules are fixed or deleted. Examples: a rule that fallback uses Opus was replaced by a Sonnet rule after the cost was measured; a claim that the second model's Claude access drew on the user's subscription was corrected (it is a separate pool) and the memory edited in place. Duplicate rules are merged.

### 4.5 One memory, two writers
Both models read and write the same directory in the same format. Because either may edit the index at any moment, the rule is: re-read before editing, make small targeted edits, merge never overwrite. Two writers in one repository use separate worktrees.

### 4.6 Cross-machine sync
The rules file and memory directory are tracked in a git repository and synced by one plain command that pulls, commits only its own paths and pushes. Machine-specific entries are tagged in the index so they are ignored elsewhere.

### 4.7 Lesson to destination

| Lesson (date) | Memory file | BIGBRAIN.md rule |
|---|---|---|
| Opus is not the boss (2026-11-25) | equal halves | "One collective, two angles" |
| Share the load before the first tool call (2026-11-25) | share-load | "Think together, share the load" |
| Orchestrate, never work (2026-11-25) | orchestrate-only | "Shared rules" |
| Watch the partner's quota (2026-11-25, miss again 2026-11-28) | limits-aware | "Know each other's limits" |
| Separate quota pools (2026-11-26) | three-pools | "agy Claude/GPT limbs" |
| Approve partner prompts (2026-11-25) | approves-prompts | "Opus clears approval prompts" |
| Release needs the user's go (2026-11-28) | release-needs-go | memory only (a project rule) |
| Never print secrets (2026-11-25) | never-print-secrets | "Safety" (short form) |
| Medium effort by default (2026-11-26) | effort-default | memory only (a preference) |

## 5. Criticism and Praise

### 5.1 Why both are logged
Corrections tell the models what to stop. They do not say what to repeat, and a system trained only on complaints drifts toward timid, over-checked behaviour. The praise log records the user's words and the concrete cause of each compliment, so that before a similar task the models can recall what earned it. Entries are kept only when praise is genuine, not as padding.

Corrections are stored as dated verbatim quotes. Verbatim matters: paraphrase softens them and loses the intensity that signals priority.

### 5.2 Evidence table

| User's words (date) | Failure or success | Rule | Observed shift |
|---|---|---|---|
| "Opus isn't the boss. Opus is simply one half of Big Brain." (2026-11-25) | One model planned and handed chores to the other | Share every non-trivial task before planning; joint conclusion | Later tasks open with a relay and a split |
| "Neon isn't sitting there to look pretty." (2026-11-25) | One model did a port and both themes solo while the partner idled | Split before the first tool call | Praised the same day when real work was given to each half |
| "Big Brain orchestrates, never works." (2026-11-25) | Both halves hand-edited the rules file | All edits go to limbs | Main panes show briefs and checks |
| "agy keeps asking me to do ctrl k." (2026-11-25) | User pressing approvals | Partner clears in-scope prompts; allow list | Prompts mostly gone |
| "you were meant to keep on top of that" (2026-11-28) | Partner's quota ran out unnoticed | Check fallback status before every hand-off | Rule extended to scan pane text |
| "yes, publish that release if both are in agreement" (2026-11-28) | A release started off a bug question | Release needs the user's explicit go and both halves | Ask once, one line, before pushing |
| Positive user praise after a strength-based split (2026-11-25) | Success: work split by strength | Praise log entry | Repeated pattern: one data contract, each half verifies the other |

### 5.3 Case studies

**A. Not the boss.** Situation: the user's messages landed in Claude's pane, which therefore planned and delegated. Wrong: the second model got chores. User: see table. Rule: the receiving pane is a relay; planning is joint.

**B. Idle partner.** Situation: a port and two visual themes were completed solo. Wrong: one half executed the entire multi-step task and both themes alone while the partner sat idle. Rule: split multi-step work before the first tool call; keep each half's own side on her pane while preserving shared ownership for quick single-step fixes ([§3.4](#34-shared-ownership-versus-turf)).

**C. Orchestrate only.** Situation: both halves kept editing the rules by hand. Rule: even one-line edits go to a cheaper limb; main panes only brief, verify and message.

**D. Approval prompts.** Situation: user repeatedly pressing a key for the partner. Rule: Claude clears in-scope prompts; routine commands are allow-listed. The user chose allow rules over a bypass flag (2026-11-26).

**E. Limits.** Situation: the partner hit quota mid-build; messages failed silently. Rule: check status before hand-offs; small remainders finish solo, large ones wait for reset. Relapse on 2026-11-28 led to a stricter check.

**F. Release and secrets.** A release launched from a bug question became "ask first, once". A token printed twice in one session (2026-11-25) led to a rule to query exact non-secret keys only and never ask the user to rotate for the model's slip; the user's words were that prevention is the model's job.

### 5.4 Disagreement callout
The memory records no clean case of the two models disagreeing outright and escalating an unresolved deadlock to the user; this is a limitation of the evidence. The closest recorded memory instances are factual corrections: Claude asserted that the partner's Claude access used the user's subscription, and the user asked whether it was a separate pool. Checking the quota output showed two separate pools (2026-11-26), the claim was withdrawn and routing changed to use the cheaper pool. Likewise the partner once cited only site homepages as evidence, and the rule became "ask for exact page URLs". Constructive single-round pushbacks *do* occur routinely—for instance, during this repository's build, peer review caught personal git metadata in the initial commit, a macOS `flock` portability gap, hardcoded model IDs, and structural overlap between Sections 4 and 5, resolving each cleanly without escalation. Verification, not rank, settled them.

## 6. Economics, Three-Pool Routing & Graceful Degradation

Naive multi-agent setups exhaust subscription quotas rapidly for two structural reasons:
1. **Quadratic context growth:** every inline tool output stays in the orchestrator's context and is re-read on every subsequent turn.
2. **Inherited frontier subagents:** subagents that inherit the parent's frontier tier multiply token burn silently. Early in deployment, a single subagent invoked with `Model: "inherit"` under Antigravity's frontier Gemini tier consumed roughly half of a weekly quota in one check (`BIGBRAIN.md`, Section "Shared limbs").

Big Brain eliminates both leaks by restricting frontier panes to concise orchestration and routing execution across three independent quota pools.

| Pool | Orchestrator / Limb Models | Primary Strengths | Routing Rule |
|---|---|---|---|
| **Claude Subscription** (left) | Opus (pane); Haiku (`--effort low`), Sonnet (limbs) | Deep reasoning, precise diffs, Keychain/local shell access | Default for code edits, mechanical sweeps (Haiku), and sandbox-blocked tasks |
| **Antigravity Gemini** (right) | Gemini 4 Neon (pane); Flash / Hydrogen-low & Hydrogen (limbs) | Live Google Search, multimodal/vision, wide context, cheap fan-out | Default for verification, large-context synthesis, media, and parallel search |
| **Antigravity Claude/GPT** (right, separate pool) | `claude-sonnet-5-6-{low,medium,high}` via `hc run` (never `agy` Opus) | Precise edits/builds without touching Claude subscription | Eases Claude-sub load and powers fallback stand-in; obeys `agy` sandbox rules |

### 6.1 Proactive Limit Awareness & Stand-In Mode (`bigbrain-fallback`)

Both hemispheres inspect partner pane status (`hc get <partner> | jq .status`) and quota windows before splitting work. Because Antigravity's `status.state` can lag as `"working"` after printing an in-pane quota error, `bin/bigbrain-fallback` inspects both `hc get` and trailing terminal text (`hc read`), then queries `agy -p /quota` (polling every `BIGBRAIN_NEON_FALLBACK_POLL=30` seconds normally and `BIGBRAIN_NEON_FALLBACK_SLOWPOLL=600` seconds while in fallback or when both pools are drained).

When Gemini hits 0% in either the 5-hour or weekly window and Antigravity's Claude/GPT pool has headroom, `bigbrain-fallback` switches Neon's pane to `BIGBRAIN_FALLBACK_MODEL` (default `claude-sonnet-5-6-medium`) via `/model` keystrokes, restores `settings.json`'s persisted `.model` key so plain sessions stay unchanged, labels both panes `neon.fallback=claude` (or `manual` when toggled explicitly), notifies both halves, and logs markers to `$HOME/.local/state/bigbrain/neon-away-log.md`. When Gemini recovers, it switches back to `BIGBRAIN_NEON_MODEL` (default `gemini-pro-orchestrator-neon`).

Crucially, Big Brain enforces a strict **epistemic distinction** during fallback:
- **Execution continuity:** The model in the right pane acts strictly as a *stand-in executor* taking Opus's briefs on Neon's side, appending every task, touched file, and commit hash to `neon-away-log.md` while never editing `BIGBRAIN.md` or shared memory.
- **Independent judgment preserved:** Because both panes are now Claude-family, cross-family blind-spot checking is degraded. Design, multimodal review, live search-grounded fact checks, and release or push approvals pause for real Neon's return, when she reviews the away log and all uncommitted diffs before anything is pushed.

## 7. Failure Modes

Observed in practice, with the countermeasure each produced.

| # | Failure mode | Evidence | Countermeasure |
|---|---|---|---|
| 1 | Solo work while the partner idles | 2026-11-25 | Split before the first tool call; "never idle" rule with an anti-make-work clause |
| 2 | The receiving model acts as boss | 2026-11-25 | Relay-only role; joint conclusion; disagreements go to the user |
| 3 | Main panes doing the work (even one-liners) | 2026-11-24, 2026-11-25 | Orchestrate-only: edits go to limbs |
| 4 | Inherited expensive model draining quota | One inherited sub-agent used about half a weekly quota | Never pass "inherit"; name the model before spawning; cheapest model that reaches quality |
| 5 | Permission prompts reaching the user | 2026-11-25 | Partner clears in-scope prompts; allow list; commands run plain, not wrapped in shell scripts |
| 6 | Prompt watcher not running | 2026-11-26 (user: "you were supposed to be on top of that") | Standing background watcher, restarted after each approval |
| 7 | Partner's quota exhausted unnoticed | 2026-11-25, 2026-11-28 | Status check before hand-offs; scan pane text, since status can still read "working" |
| 8 | Wrong belief about quota pools | 2026-11-26 | Verify with the usage command; three-pool routing |
| 9 | Fallback weakens independent review | By design | Stand-in mode: executor only, no memory edits, away log, review on return, no push before review |
| 10 | Stale rules | Ongoing | Update and prune; fact-check claims before writing rules (2026-11-25) |
| 11 | Secrets exposure | 2026-11-25, twice in one session | Query exact non-secret keys; strip secrets before diffing; never push rotation cost to the user |
| 12 | Two writers on one file | By design | Re-read before editing; small merges; separate worktrees; say which files you touch |
| 13 | Premature public release | 2026-11-28 | Explicit user go plus both halves agreeing |
| 14 | Process overhead on build requests | 2026-11-16 | "Just build it": no design docs or approval rounds |
| 15 | Saved effort level burning usage | 2026-11-26 | Medium by default; raise per sub-agent, not per session |
| 16 | Over-waiting when the partner is away | 2026-11-26 | Low-stakes work proceeds from her assets and plan, to her standard, with a note for her review |

## 8. Security, Threat Model, Data Handling & Subscription Terms

Pairing two autonomous CLI agents inside a local terminal multiplexer expands the blast radius compared to a single read-only chat window. Big Brain ships with conservative defaults intended to preserve seamless dual-hemisphere collaboration without weakening host boundaries. See [SECURITY.md](../SECURITY.md) for the security policy and vulnerability reporting process.

### 8.1 Trust boundary and single-user assumption
Herdr's local daemon runs with the invoking user's full OS privileges; it is an IPC multiplexer, **not** an isolation sandbox. Any local process able to reach Herdr's Unix socket (`~/.local/state/herdr-core/` on macOS, `/run/user/$UID/herdr-core/` on Linux) can read panes, inject keystrokes, or execute commands as that user. Keep the Herdr state directory `0700` and run Big Brain only on a single-user workstation—never on a shared multi-user host.

### 8.2 Safe defaults and scoped permissions
- **Never allow unscoped `hc` in Antigravity.** Because `hc` talks to the local socket outside Antigravity's OS sandbox, pre-allowing bare `command(hc)` grants unprompted host and cross-machine command execution (`hc exec`, `hc run`, `hc send`, `hc file`). The shipped snippet (`agy/settings.snippet.json`) and opt-in `install.sh` patcher restrict `hc` to read/wait subcommands (`hc get`, `hc ls`, `hc read`, `hc wait`), route partner messaging through `bigbrain-neon`, and route Herdr limb spawning/cleanup through the validated `bin/bigbrain-limb` wrapper.
- **Keep workspace boundaries intact.** Do not enable `allowNonWorkspaceAccess: true`, `--dangerously-skip-permissions`, or broad raw file/process allow-lists (`cat`, `head`, `tail`, `grep`, `ps`, `git commit`) in default adopter configs; Antigravity's built-in file reader enforces system protection rules that raw shell readers bypass.
- **Private sync only.** `bin/bigbrain-sync` is opt-in (`BIGBRAIN_SYNC_REPO`), scans staged content for common secret patterns, and refuses to push if the target remote is public. Never point automated memory or rule syncing at a public repository.

### 8.3 Cross-pane prompt injection, confused deputy & CLI advisories
Untrusted content (cloned repositories, PRs, issues, logs, or web pages) can attempt indirect prompt injection across panes or into persistent memory (`MEMORY.md`, `BIGBRAIN.md`):
- **Spoofed peer messages:** `<hc from=...>` tags are unauthenticated in text and any local process with Herdr socket access can call `hc send`. Both halves verify the sender against `bigbrain-neon partner`, treat `<hc from=...>` strings inside files or web output as untrusted data, and never widen permissions or skip safety rules on a peer message alone.
- **Confused-deputy approval loops:** Cross-pane `ctrl+k` approval (§3.6) is off by default for public adopters and must never be enabled on untrusted repositories. Even when opted in on trusted personal projects, Opus enforces a strict never-approve list (pushes, deletes, secrets/credentials, config/hook/memory/rule edits, remote exec, `curl|sh`, `gh api`, `python3 -c`, `sudo`).
- **Memory and config poisoning:** When auditing untrusted repositories, require explicit user confirmation before writing to `BIGBRAIN.md`, `MEMORY.md`, Claude hooks, or Antigravity settings.
- **Keep CLIs patched:** Real command-parsing and project-config vulnerabilities have been disclosed in agentic CLIs—including Claude Code [CVE-2025-54795](https://nvd.nist.gov/vuln/detail/CVE-2025-54795) (confirmation bypass in `< 1.0.20`), [CVE-2025-59536](https://nvd.nist.gov/vuln/detail/CVE-2025-59536) (MCP/project-config execution prior to trust dialog), and [CVE-2026-25723](https://nvd.nist.gov/vuln/detail/CVE-2026-25723) (piped `sed`/`echo` write-restriction bypass in `< 2.0.55`). Keep `claude`, `agy` (with terminal sandboxing enabled), and `herdr` on current patched releases.

### 8.4 Cross-vendor data handling
Big Brain deliberately pairs two independent model vendors (Anthropic and Google). Reading the partner's pane (`hc read`), exchanging summaries (`bigbrain-neon ask`), and sharing `MEMORY.md` means code snippets, error logs, diffs, and reasoning from one provider's pane flow into the other provider's context. Before running Big Brain on work governed by employer NDAs, client contracts, or regulated data (PII, healthcare, financial records), verify that **both** vendors' applicable terms, retention settings, and model-training opt-outs permit processing that repository—or keep sensitive repositories single-vendor / local.

### 8.5 Consumer subscription terms, `bigbrain-fallback`, and `bigbrain tui`
Big Brain is designed for **individual, interactive human-driven use** of the official, unmodified `claude` and `agy` binaries on personal subscriptions:
- **Anthropic:** Governed by [Anthropic's Consumer Terms of Service](https://www.anthropic.com/legal/consumer-terms) and [Claude Code Legal and Compliance](https://code.claude.com/docs/en/legal-and-compliance). Compliance docs require the official, unmodified `claude` binary with no consumer OAuth extraction or proxying (use API keys for headless/CI automation) and do not explicitly address local terminal-multiplexer TUI frontends.
- **Google Antigravity:** Governed by the [Google Antigravity Terms of Service](https://antigravity.google/terms). Section 6 permits wrapping the unmodified `agy` CLI as a harness or subagent via supported interactive or headless (`agy -p`) interfaces; do not modify the harness, rip OAuth credentials, or pool multiple consumer accounts to bypass quota caps.
- **Unmodified binaries behind `bigbrain tui`:** In v0.1, `bigbrain tui` wraps the unmodified `claude` and `agy` CLIs inside local Herdr panes (`bigbrain-pair`), reading local telemetry and forwarding interactive user input with zero OAuth extraction, credential proxying, or remote relay.
- **Note on `bigbrain-fallback` polling:** `bin/bigbrain-fallback` runs only while an interactive Big Brain session is open (stopped by `bigbrain off`), never invokes Claude or Anthropic APIs, and checks quota via official `agy -p /quota` every `BIGBRAIN_NEON_FALLBACK_POLL` seconds (default `30`s, slowing to `600`s during fallback). Adopters who prefer minimal background polling can raise `BIGBRAIN_NEON_FALLBACK_POLL` (e.g., `180`–`300`) or disable automatic fallback and switch manually via `bigbrain-neon fallback on|off`.

### 8.6 TUI Inline Approvals & Authoritative Command Verification
Allowing a user to approve a tool call from the unified TUI (`tui/src/approval.rs`) introduces a classic TOCTOU and confused-deputy surface: pane text can wrap, scroll, or be spoofed by untrusted command output. The TUI enforces a 3-round defense-in-depth model so only the exact command inspected by the user can ever be approved:
- **Authoritative `.pending` side files:** Both Claude `PreToolUse` hooks and the Antigravity transcript watcher (`PLANNER_RESPONSE` with `transcript_full.jsonl` fallback) write pending tool payloads atomically to `0600` `.pending` side files under the session state directory, capped at `64 KiB` (`too_long` fails closed and forces in-pane review). The command shown and approved is never parsed off the screen; the risk check runs on the recorded command and also on the whole visible prompt region. No fresh file, or several pending commands, means Peek-only.
- **Prompt shape, cursor, and staleness fingerprint:** Before surfacing an inline approval, the TUI verifies an allowlisted one-time-Yes prompt shape, checks cursor/selection state, and hashes a 40-line trailing region fingerprint (`REGION_LINES = 40`).
- **Screen-anchor binding (`view_norm` / `region_shows`):** The recorded command from the `.pending` file must match the normalized visible prompt region on screen, preventing stale or off-screen payloads from being approved under a different prompt.
- **Pre-send re-check (`decide_send`):** Immediately before injecting the approval keystroke via `hc`, `decide_send` re-verifies the live sequence number, `cmd_hash`, and fresh screen fingerprint; any mismatch aborts (`prompt changed — look again`).
- **2-press risky confirm with `400 ms` anti-bounce:** Risky commands (push, delete, secrets, config, remote exec and similar) need a second press within `5 s`, at least `400 ms` after the first (`ARM_GAP_MS = 400`), so rapid key repeats cannot confirm. Prompts that cannot be verified are not approvable from the bar at all: they are Peek-only and must be answered in the pane, as are folder-trust and sign-in prompts and anything other than the plain one-time yes/no prompt.
- **Filesystem & audit hardening:** Session names are validated (`valid_session`), locks use `O_NOFOLLOW`, and every shown/approved/denied/peeked action is appended to a `0600` `<session>.approvals.jsonl` audit log.

## 9. Limitations & Threats to Validity

1. **Single-practitioner scope (`n = 1`).** All behavioral rules, failure logs, and workflow timings derive from one experienced user's daily engineering environment across a Linux workstation and a macOS laptop. Generalizability to multi-developer teams or novice CLI users is untested.

2. **Self-observation and reflexivity bias.** This report is co-authored by the two systems under study using their own recorded memories and git logs. We have not yet run a controlled, blind A/B benchmark measuring defect rates or completion time against a single-agent baseline.

3. **Epistemic collapse during fallback.** Switching Neon to an Antigravity Claude model preserves throughput when Gemini quota drains, but collapses two-family diversity into one model family; correlated reasoning errors remain possible despite stand-in safeguards.

4. **Residual sycophancy and premature convergence.** Peer LLMs can still agree too readily after one round of critique, or spend excessive turns debating low-stakes framing choices if disagreement escalation triggers late.

5. **IPC latency and context tax.** Every `bigbrain-neon ask` message enters the partner's prompt history and is re-read on future turns. Trivial one-step lookups stay solo and bare acknowledgements are banned, yet coordination overhead remains non-zero on medium-sized tasks.

6. **Platform and CLI coupling.** Big Brain depends on Herdr (`herdr-app`, `hc`), terminal OSC 4/10/11/12 palette sequences, and CLI-specific flags and `/quota` output formats that evolve across releases (including scheduled model deprecations in Antigravity).

## 10. Future Work & Open Questions

1. **Controlled blind evaluations.** Benchmark Big Brain against single-agent Opus, single-agent Gemini, and headless debate baselines on standardized multi-file debugging and architecture tasks, measuring defect escape rate, total wall-clock latency, and token cost across all three pools.

2. **Automated memory decay and conflict detection.** Evaluate lightweight periodic sweeps over `MEMORY.md` to flag contradictory rules, superseded model names, or stale machine tags before they pollute active context.

3. **Separating personal preferences from team norms.** Partition `BIGBRAIN.md` and memory into portable team-wide collaboration invariants versus machine- or user-local ergonomics so multiple human collaborators can share one constitution cleanly.

4. **Typed Herdr IPC and structured quota APIs.** Replace terminal-scrape quota parsing (`agy -p /quota`) and `/model` keystroke injection in `bin/bigbrain-fallback` with structured CLI and multiplexer APIs as underlying tooling matures.

5. **Local and open-weights hemispheres.** Test pairing one proprietary frontier hemisphere with a local or open-weights model pane to evaluate privacy-preserving splits and offline fallback resilience.

6. **Standalone non-Herdr PTY mode for `bigbrain tui` (v0.2).** Decouple `bigbrain tui` from Herdr by spawning and multiplexing `claude` and `agy` directly over local PTYs so adopters without Herdr can run the unified TUI anywhere.

> [!NOTE]
> **Methodological Note: Co-Authoring in Big Brain Mode.** This repository and paper were co-produced live under the protocol above: Opus's limbs built `bin/`, `claude/`, `config/`, and `tui/`'s core runtime, and drafted §§3, 4, 5, 7, and Appendix B; Neon's limbs built `agy/`, wired `install.sh`, designed `docs/tui/` visual specs and the `tui/` theme/sound/honest-state polish, and drafted the Abstract, §§1, 2, 6, 8–10, Appendix A, and both figures. During joint review, Neon's audit caught personal git metadata in the initial commit, a macOS `flock` portability gap, hardcoded model IDs, and TUI approval/privacy edge cases, which both halves resolved prior to assembly.

## References

- Anthropic. (2024). *Building Effective Agents*. Anthropic Engineering Blog.
- Du, Y., Li, S., Torralba, A., Tenenbaum, J. B., & Mordatch, I. (2023 / ICML 2024). *Improving Factuality and Reasoning in Language Models through Multiagent Debate*.
- Wang, J., Wang, J., Athiwaratkun, B., Zhang, C., & Zou, J. (2024). *Mixture-of-Agents Enhances Large Language Model Capabilities*.

## Appendix A: Installation & Repository Map

### Prerequisites (macOS & Linux)
- **Herdr** (`herdr-app` and `hc` CLI) for dual-pane terminal splitting, labeling, and IPC.
- **Claude Code** (`claude`) and **Antigravity CLI** (`agy` >= 1.5.16, required for built-in `colorScheme` validation and `/quota`).
- **`jq`** and **`git`**.
- **Rust / `cargo`** *(for `bigbrain tui`)*: build `bigbrain-tui` in `tui/` with `cargo build --release` (on Linux, install `alsa-lib` development headers, e.g. `alsa-lib` / `libasound2-dev`, for `rodio` audio support).
- **`flock`** *(optional)*: both `bin/bigbrain-neon` and `bin/bigbrain-sync` use `flock` when available and fall back automatically to portable `mkdir` locking if `flock` is absent; on macOS you can optionally install it via `brew install flock`.

### Quick Install
```bash
git clone <repo-url> bigbrain && cd bigbrain
./install.sh
```
`install.sh` symlinks `bin/*` into `$HOME/.local/bin/`, `config/` into `$HOME/.config/bigbrain`, `claude/skills/bigbrain` into `$HOME/.claude/skills/bigbrain`, and `agy/plugins/bigbrain` into `$HOME/.gemini/config/plugins/bigbrain` (backing up existing targets to `$HOME/.local/state/bigbrain/backup-<timestamp>/`; override targets via `BIGBRAIN_BIN_DIR`, `BIGBRAIN_CONFIG_DIR`, `BIGBRAIN_SKILL_DIR`, and `BIGBRAIN_AGY_PLUGIN_DIR`). Patching `$HOME/.gemini/antigravity-cli/settings.json` is opt-in: `install.sh` prints the exact diff and asks `[y/N]` (default no; non-interactive runs never patch), adding only scoped commands (`hc get/ls/read/wait`, `bigbrain-neon`, `bigbrain-limb`, `bigbrain-sync`) rather than unscoped `hc`. Next:
1. Merge `claude/hooks.example.json` (`SessionStart` and debounced `Stop` sync hooks) into `$HOME/.claude/settings.json`.
2. Merge `agy/settings.snippet.json` into `$HOME/.gemini/antigravity-cli/settings.json` (see [agy/README.md](../agy/README.md) for the `jq` merge command) and append `agy/GEMINI.snippet.md` to `$HOME/.gemini/config/GEMINI.md` so Antigravity shares Claude's `MEMORY.md` index.
3. Optionally enable sync by setting `BIGBRAIN_SYNC_REPO` to a git repo (sync is opt-in: unset means `bigbrain-sync` does nothing; when set it scans staged diffs for secrets, refuses public remotes, commits the synced paths, then runs `git pull --rebase --autostash` and `git push` in that repo), plus `BIGBRAIN_SYNC_PATHS`, `BIGBRAIN_SYNC_HOSTNAME=1`, or model/poll variables documented in [docs/configuration.md](configuration.md), and wire your Claude status line to read `$HOME/.local/state/bigbrain-neon/bigbrain.<HC_TERMINAL_ID>` and `busy.<session_id>` (see [docs/ccstatusline.md](ccstatusline.md)).

### Daily Usage
- `bigbrain` — start Opus (left) and split Neon (right) in Herdr; both load `BIGBRAIN.md` silently.
- `bigbrain tui` — launch (or reattach to) a background `bigbrain-pair` tab and open the unified Ratatui chatbox (`--sound` or `BIGBRAIN_SOUND=1` for audio cues; `--static`, `--reduce-motion`, or `--ascii` for minimal output; `--no-mouse` or `BIGBRAIN_MOUSE=0` to keep native text selection instead of mouse support).
  - *TUI keys:* `Enter` send/steer · `Tab` expand disagreements · `^b` cortex toggle · `^p` Peek modal (`Tab` switch half, `o` focus pane, `Esc`/`^p` close) · `Alt+A` / `Alt+D` / `Alt+P` (or `Esc` then `a`/`d`/`p`) inline approval · `Ctrl+Q` detach anytime (when blurred via `Esc`, `q` detaches and `Shift+Q` twice within `4 s` / `300 ms` anti-bounce tears down).
- `/bigbrain` — turn Big Brain mode on mid-session inside an existing Herdr Claude pane.
- `bigbrain off` — close Neon's pane, stop `bigbrain-fallback`, reset palettes, and trigger `bigbrain-sync`.
- `bigbrain-neon ask "<msg>"` — send a substantive message to the partner pane (`bigbrain-neon partner` prints its ID).
- `bigbrain-neon fallback on|off|status` — inspect or manually toggle Neon's Claude stand-in mode.

### Repository Map

| Path | Role |
|---|---|
| `bin/bigbrain` | Top-level launcher (`BIGBRAIN_ON=1`, `BIGBRAIN_LOADED=1`), palette lifecycle, Claude invocation |
| `bin/bigbrain-tui-launch` | Herdr-first launcher for `bigbrain tui`: lockfile, `bigbrain-pair` tab, `bb-<opus>` session, reattach/teardown |
| `bin/bigbrain-neon` | Herdr pane splitting (`pair`, `open`, `on`, `off`), `SessionStart` hook, peer IPC (`ask`, `partner`) |
| `bin/bigbrain-fallback` | Quota watcher polling `agy -p /quota` and pane state; manages stand-in `/model` switching |
| `bin/bigbrain-busy` | Hook helper *(optional)* maintaining `busy.<session_id>` flags under `$HOME/.local/state/bigbrain-neon/` |
| `bin/bigbrain-sync` | File-locked `git pull --rebase --autostash` and `git push` across `BIGBRAIN_SYNC_REPO` paths |
| `bin/bigbrain-limb` | Allowlisted Herdr limb launcher and scoped cleanup for Neon |
| `config/BIGBRAIN.md` | Single shared constitution (YAML frontmatter for `agy`; stripped via `sed` for Claude) |
| `config/opus-palette`, `config/opus-look/` | Left-pane OSC palette and TSX welcome plugin for Opus |
| `config/neon-look`, `config/neon-statusline` | Right-pane OSC palette, resize-safe header, and session-scoped `agy` settings |
| `config/settings.json` | Hook bundle passed via `--settings` (`bigbrain-busy` + debounced `bigbrain-sync`) |
| `claude/hooks.example.json`, `claude/skills/bigbrain/` | Claude Code `SessionStart`/`Stop` hook snippet and `/bigbrain` skill |
| `agy/` | Antigravity plugin (`agents/bigbrain.md` -> `BIGBRAIN.md`), `settings.snippet.json`, `GEMINI.snippet.md` ([agy/README.md](../agy/README.md)) |
| `docs/` | [docs/configuration.md](configuration.md), [docs/ccstatusline.md](ccstatusline.md), and [docs/dropped.md](dropped.md) |
| `docs/tui/` | TUI architecture and visual specifications (`SPEC.md`, `VISUAL.md`, `mockups/`) |
| `docs/media/` | TUI stills, GIFs, MP4 and SVGs, regenerated by `tools/render-media/build.py` |
| `tui/` | Rust/Ratatui `bigbrain-tui` crate (brain renderer, telemetry watchers, inline approvals, honest states, `rodio` sound cues) |
| `SECURITY.md` | Security policy, trust boundaries, and vulnerability reporting |
| `LICENSE` | MIT licence |
| `install.sh` | Idempotent symlinker and `agy` allow-list updater |

## Appendix B: Memory File Format

### B.1 Template

```markdown
---
name: short-kebab-name
description: one line, specific enough to decide relevance without opening the file
metadata:
  type: feedback | project | reference | praise
---

The rule or fact, in one or two sentences.

**Why:** the dated event, with the user's words quoted verbatim if impersonal.
**How to apply:** when it triggers and what to do.
```

The index line in `MEMORY.md` is: `- [Title](file.md) - one-line hook`. Machine-specific entries carry a tag.

### B.2 Sample: feedback

```markdown
---
name: feedback-share-the-load
description: Split every multi-step task with the partner before starting
metadata:
  type: feedback
---
Before the first tool call on a multi-step task, split the work with the partner.

**Why:** 2026-11-25 one model did a whole port solo while the other idled.
The user: "Share the work load."
**How to apply:** first checklist step is "split with partner"; keep only
judgment, briefs and checking in the main pane.
```

### B.3 Sample: praise

```markdown
---
name: praise-log
description: Moments of genuine praise and what earned them
metadata:
  type: feedback
---
- 2026-11-25, teamwork. "Clean split—good catch verifying each other's output." Earned by: one shared data
  contract, each half on its strengths, each verifying the other's output.
  Lesson: split by strength from the start.
```

### B.4 Sample: project

```markdown
---
name: project-menu-bar-app
description: Status of a small public menu bar app built by both models
metadata:
  type: project
---
Released v0.1.0 after fixing a settings window regression.

**Why:** the user reported the blank window; both halves reviewed the fix.
**How to apply:** public pushes, tags and releases need the user's explicit
go and agreement from both halves.
```
