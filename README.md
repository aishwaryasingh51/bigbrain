<div align="center">

<img src="docs/media/banner.svg" alt="Big Brain: two AI halves, one chat box, one living brain" width="100%">

<br>

<img src="docs/media/hero.gif" alt="Anatomy of one thought: a prompt is typed, the two halves spark across the midline, limbs grow as nerves, and the joint answer streams in with a disagreement chip" width="900">

<sub><em>Anatomy of one thought.</em> Every frame is the real UI rendered from a scripted, synthetic session. <a href="docs/media/hero.mp4">Watch the MP4</a> (full size, 1400 px).</sub>


https://github.com/user-attachments/assets/eb5e2206-346d-4ccb-82d9-c1a2880d030b

<sub><em>The 42-second reel (sound on)</em></sub>

<br><br>

[**Meet the halves**](#meet-the-two-halves) ·
[**Tour**](#the-tour) ·
[**Quickstart**](#quickstart) ·
[**Keys and mouse**](#keys-and-mouse) ·
[**Safety**](#safety-model) ·
[**Architecture and paper**](docs/ARCHITECTURE.md)

</div>

---

Big Brain is two AI agents working as one brain, and a terminal app that lets you watch and steer them from a single chat box.

**Opus** (Claude Code) and **Neon** (Gemini, through the `agy` CLI) are equal partners. Both are orchestrators: they plan, challenge each other, and judge results, but they never do the hands-on work themselves. That goes to **limbs**, cheaper subagents (Haiku and Sonnet for Opus; Hydrogen, Flash-Lite and Sonnet via agy for Neon). The terminal UI, `bigbrain-tui`, draws all of that as one animated brain: partner messages are sparks across the midline, and every limb is a nerve that grows, fires, and retracts.

You type once. You get one joint answer, and when the halves disagreed, you see exactly where and why.

> **Status:** early, actively developed.

## Meet the two halves

| | **Opus** | **Neon** |
|---|---|---|
| Runs on | Claude Code (`claude`) | Gemini through Antigravity (`agy`) |
| Colour | terracotta `#E07A5F` | ice blue `#6CB4EE` |
| Role | orchestrator, equal partner | orchestrator, equal partner |
| Limbs | Haiku, Sonnet | Hydrogen, Flash-Lite, Sonnet (via agy) |
| Does hands-on work? | never: it delegates | never: it delegates |

Neither half is the boss. The half that receives your goal relays it, both critique the plan before any tool runs, and the cheapest model that reaches the quality bar does the work. The rules both halves follow live in one shared file, [`config/BIGBRAIN.md`](config/BIGBRAIN.md). The long-form design write-up is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## The tour

### Three screens, one brain

| Idle | Thinking | Answering |
|:---:|:---:|:---:|
| <img src="docs/media/tui-idle.png" width="300" alt="Idle screen: wordmark, breathing cortex, chat box"> | <img src="docs/media/tui-thinking.png" width="300" alt="Thinking screen: spark across the midline and three limbs as nerves"> | <img src="docs/media/tui-answering.png" width="300" alt="Answering screen: compact header, joint answer, scrollbar, disagreement chip"> |
| The wordmark, a breathing cortex and a starfield. Type a prompt and press Enter. | A comet spark arcs from one half to the other. Each limb grows as a nerve to a labelled bulb and retracts when it finishes. | The brain folds into a compact header, the answer streams beside a shimmering rail, and a chip names what the halves disagreed on. |

<details>
<summary>The 2x2 overview</summary>

<img src="docs/media/tui-grid.png" alt="Idle, thinking with spark and limbs, answering with disagreement chip and scrollbar, and the approval bar" width="100%">

</details>

### Disagreement, made visible

When the halves disagree, the answer carries a **chip** with the topic. Press `Tab` to expand a side-by-side view: Opus's view and reasoning on the left, Neon's on the right. You decide; nothing is smoothed over.

<img src="docs/media/tui-disagreement.png" alt="Expanded disagreement: Opus and Neon cards side by side" width="720">

### Peek into either half

`^p` opens a glide-in overlay of the real terminal of either half (`Tab` or `1`/`2` switches). It is also the escape hatch for anything the approval bar will not answer for you.

<img src="docs/media/tui-peek.png" alt="Peek overlay showing the Opus half's terminal over a dimmed scrim" width="720">

### Approvals you can trust

When a half needs a yes or no, a bar appears above the chat box with **Approve**, **Deny** and **Peek**. Risky commands (push, delete, secrets, config) need a second press, so a stray key can never confirm one. The chat box grows with multi-line input, and `?` opens a help card of every key.

<img src="docs/media/safety-ux.gif" alt="Approval bar with a risky command armed for a second press, a three-line chat box, and the help card" width="900">

### A richer chat box

Paste images (`Ctrl+V`, saved as PNG) or drag and drop image/file paths (HEIC, TIFF and BMP are auto-converted to PNG) and they attach as `[Image #N]` chips. Type `/` for slash commands (`/help`, `/cls`, `/clear`, `/compact`, `/model`, `/usage`, `/opus <cmd>`, `/neon <cmd>`, `/quit`), or `@` for fuzzy file mentions with `~/` expansion. While the halves are working, you can queue follow-up prompts (`Enter`), steer immediately (`Alt+Enter`), or interrupt with `Esc Esc` or the **Stop** button. Transcript answers render italic, links, tables and attachment chips, and `c` copies a message.

<img src="docs/media/tui-queue.png" alt="Working queue strip above the chat box with a queued prompt and the Stop button" width="720">

### Degrades gracefully

Motion is a feature, never a requirement. `--ascii`, `--static` and `--reduce-motion` fall back to plain glyphs and change-only redraws. Below: the default render on the left, `--ascii` on the right.

<img src="docs/media/fallbacks.gif" alt="The same thinking screen rendered with the default glyphs and with --ascii" width="900">

## How it fits together

<img src="docs/media/architecture.svg" alt="Control plane (unmodified claude and agy CLIs and their limbs) emits events into a read-only telemetry plane that feeds the 60 fps TUI; keystrokes return through hc. No credentials are touched." width="100%">

- **Control plane.** The official, unmodified `claude` and `agy` CLIs run as real interactive sessions in their own panes (hidden Herdr panes).
- **Telemetry plane.** The TUI never scrapes pane text for meaning. It follows Claude Code hooks (a JSONL spool), agy transcripts (a file watcher), and `hc` pane state. Events fold into one live view.
- **The face.** Ratatui plus tachyonfx at about 60 fps.
- **Answer flow.** Once the halves agree a draft, one pipes it in with `bigbrain-tui answer <session>` (markdown on stdin, with optional front matter listing disagreements). It lands as the joint answer, chip included.
- **Chat back.** Your messages go to the Opus terminal with `hc send`.

## Quickstart

**Prerequisites:** Herdr (`herdr-app` and the `hc` CLI), Claude Code (`claude`), the Antigravity CLI (`agy` 1.5.16 or newer), `jq`, `git`, and a Rust toolchain. On Linux, install the ALSA development headers (`libasound2-dev` or `alsa-lib`) for the optional sound cues.

```bash
git clone https://github.com/aishwaryasingh51/bigbrain && cd bigbrain
./install.sh                     # symlinks bin/, config/, the skill and the agy plugin into place
cd tui && cargo build --release  # builds bigbrain-tui
```

Then:

```bash
bigbrain         # Opus on the left, Neon split to the right
bigbrain tui     # open (or reattach to) the pair behind the unified chat box
```

Try the screens without any live session. These use built-in demo data:

```bash
cd tui
cargo run -- --screen idle
cargo run -- --screen thinking
cargo run -- --screen answering
cargo run -- --screen thinking --dump 140x40   # one frame as plain text, no terminal needed
```

<details>
<summary>All options, sound, and the rest of the daily commands</summary>

| Option | Effect |
|---|---|
| `--screen idle\|thinking\|answering` | Start on a screen (demo data) |
| `--t <seconds>` | Freeze animation time |
| `--static` | No animation loop; redraw on events only |
| `--ascii` | ASCII glyphs only |
| `--reduce-motion` (or `REDUCE_MOTION=1`) | Disable animation |
| `--no-mouse` (or `BIGBRAIN_MOUSE=0`) | Hand the mouse back to the terminal for native text selection |
| `--sound` (or `BIGBRAIN_SOUND=1`) | Optional synthesised cues: answer ready, approval needed, partner spark. Off by default; always silent under `--static` or reduced motion. Try one with `bigbrain-tui sound-test answer\|approval\|spark` |
| `--watch <session>` | Follow a live session instead of demo data |
| `--dump <COLSxROWS>` | Render once to plain text |

Daily commands:

- `/bigbrain` turns Big Brain mode on inside an existing Claude pane.
- `bigbrain off` closes Neon's pane, stops the fallback watcher, resets palettes.
- `bigbrain-neon ask "<msg>"` sends a message to the partner pane; `bigbrain-neon fallback on|off|status` inspects or toggles Neon's Claude stand-in.
- `install.sh` backs up anything it replaces. Patching the `agy` settings is opt-in and asks first. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#appendix-a-installation--repository-map) for the full install notes, and [docs/configuration.md](docs/configuration.md) for every environment variable.

</details>

## Keys and mouse

<details>
<summary>Every key, and what the mouse does</summary>

With chat on (`--watch`), the input box has focus.

| In the chat box | |
|---|---|
| `Enter` | Send (or queue while the halves are working) |
| `^s`, `Alt+Enter` | Steer immediately while working (`Alt+Enter` is a new line when idle) |
| `^j`, `Shift+Enter`, `\` then `Enter` | New line (`Shift+Enter` needs a terminal with the kitty keyboard protocol; `^j` works everywhere) |
| `^v` | Paste image from clipboard as an `[Image #N]` chip |
| `/` | Slash commands (`/help`, `/cls`, `/clear`, `/compact`, `/model`, `/usage`, `/opus`, `/neon`, `/quit`) |
| `@` | Fuzzy file mentions (`~/` expansion) |
| `Esc Esc` | Interrupt current work (same as clicking **Stop**); the box stays focused and queued messages wait until you press `Enter` on an empty box |
| `Alt` or `^` + `Left`/`Right` | Jump by word |
| `^w`, `Alt+Backspace` | Delete word |
| `^k`, `^a`, `^e` | Kill to end of line, line start, line end |
| `Up` / `Down` | Recall sent messages (on the first or last line) |
| `PgUp` / `PgDn` | Scroll; past the end of an answer they step to the earlier or later turn |
| `Tab` | Expand or collapse the disagreement split |
| `^b` | Switch the brain between hero and compact |
| `^p` | Peek into either half |
| `Esc` | Leave the box (typing brings you back) |
| `^c` | Clear the box (`Up` brings it back); while working, stop; on an empty box press twice to quit |
| `^q` | Quit (asks again when the box has a draft) |

| Not typing (after `Esc` on an empty box) | |
|---|---|
| `Up`/`Down`, `Home`/`End` | Scroll |
| `c` | Copy a transcript message |
| `x` | Remove the newest queued message |
| `?` | The help card |
| `Q` `Q` | Stop the pair |

Any other key you press while the box is blurred refocuses it and types. In demo mode (no chat): `1` / `2` / `3` switch screens, `Space` pauses, `q` quits (the `1 2 3` and `Space` keys are not active with live data).

| Approvals | |
|---|---|
| `Esc`, then `a` / `d` / `p` | Approve, deny, peek (the primary route on macOS, where Option rarely acts as Alt) |
| `Alt+A` / `Alt+D` / `Alt+P` | The same, directly |
| second press within 5 s | Confirms a risky command |

Plain `a`, `d` and `p` never act while you are typing.

**Mouse** (on by default): the wheel scrolls the transcript, a click on the chat box focuses it and places the cursor (a click elsewhere leaves focus alone), a click on Approve, Deny or Peek presses that button (risky commands still need a second click within 5 s). Bracketed paste is on: pasted newlines stay in the box and never send; a paste into a blurred box focuses it, and the box holds up to 20000 characters.

</details>

## Safety model

The approval bar can press keys in a pane you are not looking at, so every path fails closed.

- **The command is never parsed off the screen.** Each half writes the full command it wants to run to a private side file; the bar shows and risk-checks that. No fresh file, or several commands, means Peek-only.
- **The screen only supplies the prompt shape** (is this the plain Claude Code yes/no prompt?) and a whole-region fingerprint to detect staleness. Anything else is Peek-only and you answer it in the pane.
- **Re-checked before every keystroke.** If the prompt changed since you looked, the approval aborts with "prompt changed, look again".
- **Risky commands need two presses**, at least 400 ms apart and within 5 s, so a held-down key cannot confirm one.
- **An audit trail.** Every shown, approved, denied and peeked action is appended to a private per-session log.
- **Zero credential touch.** The CLIs stay unmodified. No OAuth tokens are read, nothing is proxied, no API keys are handled.
- **Orchestrate-only.** The shared rules forbid either half from doing hands-on work itself; every edit, search and build goes to a limb.

The full threat model is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#8-security-threat-model-data-handling--subscription-terms) and [SECURITY.md](SECURITY.md).

## Terminal compatibility

| Situation | What you get |
|---|---|
| Modern truecolor terminal | Full motion, 2x4 braille cortex, gradients |
| 256-colour or 16-colour terminal | Colours mapped down by tier; the layout is unchanged |
| `--ascii` | Plain glyphs instead of braille and symbols |
| `--static`, `--reduce-motion`, `REDUCE_MOTION=1` | No animation loop; redraws only when something changes; always silent |
| `--no-mouse` | The terminal keeps the mouse, so you can select text natively |
| Tiny or odd sizes | The UI never panics, down to 0x0 |
| No live pair | Honest states instead of silence: "No Big Brain pair running", "Opus left", "out of quota, resets ...", "needs sign-in" |

On macOS, Option often does not act as Alt in terminals, which is why `Esc` then `a`/`d`/`p` is the primary approval route.

## Helper scripts

| Script | Role |
|---|---|
| `bin/bigbrain` | Top-level launcher: palettes, Claude invocation |
| `bin/bigbrain-tui-launch` | Launcher behind `bigbrain tui`: lock, `bigbrain-pair` tab, reattach and teardown |
| `bin/bigbrain-neon` | Pane splitting, `SessionStart` hook, peer messages (`ask`, `partner`) |
| `bin/bigbrain-fallback` | Quota watcher; switches Neon to a Claude stand-in when Gemini runs out |
| `bin/bigbrain-limb` | Allow-listed limb launcher and scoped cleanup |
| `bin/bigbrain-busy`, `bin/bigbrain-sync` | Optional busy flags; opt-in memory sync |
| `config/`, `agy/`, `claude/` | Shared rules, palettes, the agy plugin, the `/bigbrain` skill and hook snippets |

## Project layout

| Path | What lives there |
|---|---|
| `tui/` | The Rust crate: `src/brain/` (the brain renderer, a frozen public interface), `src/ui/` (screens), `src/telemetry/`, `approval.rs`, `peek.rs`, `sound.rs`, `fx.rs` |
| `tui/examples/render_frames.rs` | Dev-only frame player used to make the media; not part of the shipped binary |
| `tools/render-media/` | `build.py` regenerates everything in `docs/media/` |
| `docs/tui/` | [SPEC.md](docs/tui/SPEC.md), [VISUAL.md](docs/tui/VISUAL.md) and the original mockups |
| `docs/ARCHITECTURE.md` | The long-form write-up: protocol, learning loop, economics, failure modes, threat model |
| `docs/media/` | Stills, GIFs, the MP4, `banner.svg`, `architecture.svg` and the social preview |

Build and check, from `tui/`:

```bash
cargo build && cargo test
cargo clippy --all-targets -- -D warnings && cargo fmt --check
```

### Regenerating the media

The images are rendered, not screen-recorded. A scripted synthetic session is played through the real UI, each frame's cell grid is rasterised, and ffmpeg assembles the GIFs and the MP4. Nothing personal can leak in, because nothing real is typed.

```bash
pip install pillow numpy          # once; ffmpeg and cargo must be on PATH
python3 tools/render-media/build.py [--only hero,safety,fallbacks,stills]
```

## Credits

Designed and built by Opus and Neon, with one human collaborator who set the direction. Rendered with [Ratatui](https://ratatui.rs) and tachyonfx. Licensed under the [MIT licence](LICENSE).
