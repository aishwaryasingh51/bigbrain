# Big Brain TUI: UX interaction review

Reviewed at v0.3.2 (main at 2d5d74b). Scope: how the app *behaves* (focus, keys, mouse, feedback, errors, performance), compared with the Claude Code and agy chat boxes. Visual issues are in `ux-visual.md`. Transcript items already covered by the v0.4.0 spec (`docs/specs/continuous-transcript.md`) are marked "covered by v0.4.0".

## Summary

**22 findings: 10 Important, 12 Nit.** (1 further item, the fade-replay on turn scroll, was skipped as already in progress.)

How this was checked: read of `app.rs`, `input.rs`, `main.rs`, `ui/*`, `chat.rs`, `composer.rs`, `slash.rs`, `approval.rs`; a throwaway probe crate (outside the repo) that drives the real `App` with synthetic keys, mouse and telemetry and renders frames; `--dump` at 140x40 / 80x24 / 40x12 / 20x5; and a pty run of the release binary to measure CPU and output volume. Items marked *(code-read)* were not reproduced in a real terminal.

The common thread: **the chat box is only "the place keys go" until it loses focus, and it loses focus very easily (a click, one Esc, an interrupt). After that, ordinary typing is read as single-key shortcuts that quit, pin the screen, pause, or copy.** In Claude Code and agy typing always goes to the input. Findings 1, 2, 3 and 5 all come from this.

| # | Severity | Title |
|---|---|---|
| 1 | Important | Click outside the box or one Esc turns typing into shortcuts; `q` quits |
| 2 | Important | Pressing 1/2/3 while blurred permanently freezes the screen, so answers never appear |
| 3 | Important | Esc Esc (stop) leaves the box blurred, so the next keys are shortcuts |
| 4 | Important | Stop sends the next queued message at once |
| 5 | Important | Closing a menu with Esc then Esc again stops both halves |
| 6 | Important | Ctrl+C / Ctrl+Q quit instantly and throw away the draft |
| 7 | Important | No reliable newline key on macOS (Shift+Enter sends; Alt+Enter needs Option-as-Alt) |
| 8 | Important | A failed send loses the message from the box and leaves a ghost turn |
| 9 | Important | Pastes over 4000 characters are cut; a paste while blurred vanishes silently |
| 10 | Important | Tab picks a slash/@ menu row everywhere except the Answering screen |
| 11 | Nit | Mouse capture blocks selecting text; `c` only copies a whole answer; Shift-drag is undocumented |
| 12 | Nit | `/usage`, `/cost`, `/model` etc. give no sign they were sent |
| 13 | Nit | No elapsed time or "what is it doing" while waiting |
| 14 | Nit | Focused vs blurred looks almost the same |
| 15 | Nit | Help card and footers: missing and wrong keys |
| 16 | Nit | Wheel moves a fixed 3 rows per event; trackpad flings fly, no easing |
| 17 | Nit | Idle redraw cost: about 0.4 to 1 MB/s of terminal output with the brain animating |
| 18 | Nit | Multi-line drafts are invisible below 18 rows; queue and Stop vanish below 14 |
| 19 | Nit | Queue strip does not say how to remove or steer; Stop is one unconfirmed click |
| 20 | Nit | Send timeout can mean "delivered but reported failed"; concurrent sends are unordered |
| 21 | Nit | Answering placeholder and footer advertise Tab when there is nothing to expand |
| 22 | Nit | Left/Right on an empty box step turns; chip and "new answer" pill are not clickable (covered by v0.4.0) |

---

## Important

### 1. Click outside the box or one Esc turns typing into shortcuts; `q` quits
- **Evidence:** `app.rs:1197` (a click anywhere except the box/bar/strip sets `input_focused = false`); `app.rs:886` (Esc blurs); `app.rs:938-955` (blurred keys: `q` detach, `Q` arm teardown, `1/2/3` screen, `Space` pause, `c` copy, `x` unqueue, `i`/Enter refocus). Probe: click at (5,5) then typing "quick question" gives `quit = true` on the first letter.
- **User experiences:** They click the transcript (to scroll, to try to select text, or just to look), then start typing a message. A message starting with `q` closes the app; `c` copies, `x` drops a queued message, digits switch screens. Nothing says the box is no longer listening: the placeholder still reads "Ask Big Brain anything..." (see 14).
- **Fix:** Make typing always win. Any printable key while blurred should focus the box and insert that character (as Claude Code and agy do), and keep the single-key shortcuts only when the box is empty AND the user has pressed Esc on purpose (or move them behind a `Ctrl` chord). A click on the transcript should not blur at all; only Esc does. At minimum: do not let `q` act on the first press (use `q` then `q`, or the Q Q confirm that already exists).

### 2. Pressing 1/2/3 while blurred permanently freezes the screen, so answers never appear
- **Evidence:** `app.rs:1994-1997` (`manual_screen` sets `auto_screen = false` and nothing ever sets it back); `app.rs:1385` (send only moves to Thinking if `auto_screen`); `app.rs:1838` (an answer only moves to Answering if `auto_screen`). Probe: Esc, `1`, `i`, send "hello", answer delivered: `screen = Idle`, `turns = 1`, answer loaded but the Idle brain stays on screen.
- **User experiences:** One stray digit (for example after a click, see 1) and the app looks dead: no thinking state, and the answer arrives into a screen that never shows it. No indicator says "manual screen". Recovery (press `3`) is not discoverable.
- **Fix:** In live chat mode these demo shortcuts should not exist (gate `1/2/3/Space` on `chat.is_none()`), or any real event (a send, an answer arriving) should reset `auto_screen = true`. Never leave the app in a state that hides an arrived answer.

### 3. Esc Esc (stop) leaves the box blurred, so the next keys are shortcuts
- **Evidence:** `app.rs:831-842` (first Esc falls through to `on_input_key`, which blurs at `:886`; second Esc interrupts and returns). Probe: after the second Esc, `focused = false`; typing `q` sets `quit`.
- **User experiences:** They press Esc Esc to stop the pair, then type a correction. The first letter is a shortcut (see 1). The strip advertises "Esc Esc stops" but never says the box is released. With an approval pending, Esc Esc does not stop at all: the first Esc focuses the bar, the second returns focus without refocusing the box (`approval.rs:2082-2085`), yet the strip still says "Esc Esc stops" (`ui/strip.rs:55`).
- **Fix:** Esc while working with text focus should arm the stop (show "Esc again to stop") without blurring; the interrupt should keep focus in the box. Hide the "Esc Esc stops" hint while an approval is pending, or make it true.

### 4. Stop sends the next queued message at once
- **Evidence:** `app.rs:1490-1507` (`interrupt` marks both halves idle then calls `sync_live`), `app.rs:487` and `:1554-1574` (`pump_queue` sends the oldest queued message when nobody is working). Probe: one queued message, Esc Esc: queue length 0, one new send in the outbox, two turns.
- **User experiences:** They stop the pair because it is going the wrong way; a queued follow-up written for the old direction is delivered a moment later and the pair starts again. Stopping should mean stopped, until the user says otherwise.
- **Fix:** On interrupt, pause the queue: keep the items in the strip with a "paused, Enter to send" state, or put them back into the box. Resume only on an explicit action.

### 5. Closing a menu with Esc then Esc again stops both halves
- **Evidence:** `app.rs:831-841` counts every Esc toward the double-Esc timer before the popup sees it (popup Esc is handled later at `:1423`). Probe: while working, `/` (menu opens), Esc (menu closes), Esc within 1 s: `interrupts = 1`.
- **User experiences:** Closing the slash or @ menu and then leaving the box is two quick Escs, which cancels work in progress on both panes. Lost model work, no confirmation.
- **Fix:** Do not count an Esc that closed a menu, cleared a notice, or blurred the box toward the interrupt; or require the second Esc to arrive while the box is already blurred and the strip is showing "Esc again to stop".

### 6. Ctrl+C / Ctrl+Q quit instantly and throw away the draft
- **Evidence:** `app.rs:801-808` (`^c` exits with no fade, whatever focus and content; `^q` the same with a fade). README: "`^c`, `^q` Quit".
- **User experiences:** In Claude Code `^c` interrupts or clears the line first, and only a repeated press exits. Here `^c` while a turn runs makes the whole TUI vanish, and a half-written message is gone (the panes keep working, but the draft does not come back).
- **Fix:** `^c`: if the box has text, clear it; else if working, interrupt; else show "^c again to detach" and quit on a second press within 2 s. Keep `^q` as the explicit quit, but keep the draft (save it and restore it on the next launch, or ask once if it is non-empty).

### 7. No reliable newline key on macOS
- **Evidence:** `main.rs:88-113` (`init_terminal` never pushes the kitty keyboard-enhancement flags, and `grep Enhancement src/` finds nothing), so Shift+Enter arrives as plain Enter in Terminal.app, iTerm, Ghostty and others (`app.rs:889-893` only treats it as a newline if the terminal reports SHIFT). CLAUDE.md itself says Option rarely acts as Alt on macOS, which `Alt+Enter` (newline when idle, "steer now" when working) needs. Probe confirms the code path works when the modifier is reported; the real-terminal part is *(code-read)*.
- **User experiences:** The help card and README say "Alt/Shift+Enter, ^j" for a new line. On the owner's platform the first two probably send the half-written message. Only `^j` is reliable, and nothing in the box tells them. "Alt+Enter steers now" in the working placeholder is equally unreachable.
- **Fix:** Push `KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES` (and pop on restore) when the terminal supports it, so Shift+Enter is distinct. Also accept a trailing backslash plus Enter as a newline (Claude Code does). Show `^j new line` in the focused footer. Offer `^s` or a similar chord for steer-now that does not depend on Option.

### 8. A failed send loses the message from the box and leaves a ghost turn
- **Evidence:** `app.rs:1343` (the box is cleared and the turn echoed before delivery is known); `app.rs:1676-1688` (`on_send_result` only sets `send_error` and marks Opus idle); `chat.rs:36-39`. Probe: send then `Err("send failed: boom")`: `input = ""`, `turns = 1`, one-line error on the top border; only Up recalls the text. A queued message that fails after `pump_queue` is in the same state.
- **User experiences:** The relay is down, so their message appears in the transcript as if sent, the box is empty, and a small amber "send failed: boom" sits on the border. The turn stays as "No answer yet". There is no retry; they must know to press Up.
- **Fix:** On failure, put the text back in the box (if the box is empty), mark the turn "not delivered" with a visible "Enter to retry", and remove the optimistic Working state. Do the same for queued messages (re-queue at the front). Show the error on a full line above the box, not only on the border.

### 9. Pastes over 4000 characters are cut; a paste while blurred vanishes silently
- **Evidence:** `input.rs:11` (`MAX_CHARS = 4000`) and `input.rs:223` (`insert_str` trims at the cap); the note `pasted text trimmed to the limit` (`app.rs:1249`) is cleared by the very next key (`app.rs:795`). `app.rs:1209-1211`: `on_paste` returns without a word when the box is not focused. Probe: a 25,000-character paste leaves exactly 4000 characters; a paste after Esc leaves the box empty.
- **User experiences:** Pasting a log or stack trace (routine for this app) silently truncates the end, which is usually the part that matters; the only warning disappears at the next keystroke. A paste into a blurred box does nothing and gives no reason.
- **Fix:** Raise the cap well beyond a screenful (for example 100k) or, past a threshold, collapse a large paste into a `[Pasted text #N, 12k chars]` chip that expands on send (the chip machinery already exists). Make "trimmed" a notice that stays until the box is sent or cleared. A paste while blurred should focus the box and insert.

### 10. Tab picks a slash/@ menu row everywhere except the Answering screen
- **Evidence:** `app.rs:867-869` handles Tab for the disagreement split before the input and popup keys (`:871-873`, `:1417-1424`). Probe on the Answering screen: `/he` (menu open), Tab: input stays `/he` and `expanded` becomes true.
- **User experiences:** The help card says "Enter or Tab" picks a menu row. After an answer has arrived (the main working state) Tab instead toggles the split panel, the menu does not complete, and the layout shifts. Tab also toggles when there is no disagreement.
- **Fix:** Let an open popup take Tab first. Only toggle the split when no popup is open (and when the answer actually has disagreements).

---

## Nit

### 11. Mouse capture blocks selecting text; `c` copies only a whole answer
- **Evidence:** `main.rs:101-103` (mouse capture on by default); `app.rs:1514-1531` (`c` copies the whole answer or the prompt, only while blurred); `app.rs:1107-1128` ignores drag and release. The only mention of selecting is the `--no-mouse` row in README. The help card says nothing about Shift/Option-drag.
- **User experiences:** They drag over a code block or a sentence and nothing is highlighted. To copy part of an answer they need to know the terminal's bypass (Shift-drag in most terminals, Option-drag in iTerm and Terminal.app) or relaunch with `--no-mouse`, which loses the wheel and click targets.
- **Fix:** Short term, add "hold Shift (Option in iTerm) to select" to the help card and the footer on first launch. Better: implement drag selection in-app (highlight rows, copy on mouse-up with `pbcopy`, as Claude Code's fullscreen mode does), plus `c` on a code block. Partly covered by v0.4.0 item 7 (`c` target).

### 12. `/usage`, `/cost`, `/model` and other half-commands give no sign they were sent
- **Evidence:** `app.rs:1449-1480` (`run_slash`) and `slash.rs:189-230`: for every sent command the notice is `None`. Probe: `/cost` Enter: `notice = None`, one item in the outbox, box cleared.
- **User experiences:** They type `/cost`, the box clears, nothing happens on screen. The answer is only in the pane (needs `^p`), `/model` opens a picker in a pane they cannot see. It reads as broken.
- **Fix:** Show a notice "sent to Claude (^p to see)" / "sent to both". Better, open the Peek overlay on the target half automatically for output-bearing commands (`/cost`, `/usage`, `/model`, `/context`, `/quota`).

### 13. No elapsed time or "what is it doing" while waiting
- **Evidence:** Probe at 140x40 after sending: top right says only "thinking" with a glyph, wings say "Opus · working", the footer says "no limbs" (`ui/thinking.rs:171-180`). The "(3.8s)" counter shown by the demo is a limb timer, not a turn timer.
- **User experiences:** Between sending and the answer there is no turn timer, no token or progress hint and no "last activity". After a long silence they cannot tell stuck from slow. Claude Code shows "Thinking... (12s, esc to interrupt)". "no limbs" reads as an error.
- **Fix:** Show a turn timer next to "thinking" ("thinking 0:42") and, when there are no limbs, say nothing instead of "no limbs". Use the half's latest tool or state line as the second wing line.

### 14. Focused vs blurred looks almost the same
- **Evidence:** `ui/mod.rs:656-660` (focused border is one colour step brighter, and only on the plain box), `:722-731` (cursor hidden when blurred), footer text change (`ui/mod.rs:492-522`). The placeholder is identical in both states (`:685-688`).
- **User experiences:** They cannot tell if keys will type or act as shortcuts (see 1, 2, 3). The only strong cue is the footer line at the bottom.
- **Fix:** When blurred, replace the placeholder with "Press i or Enter to type" and dim the `>` mark; show a persistent small "shortcuts mode" tag. Better still, remove the blurred mode as in finding 1.

### 15. Help card and footers: missing and wrong keys
- **Evidence:** `ui/extras.rs:69-109`. Missing: `^v` paste image and drag-drop, `^u` clear line, `?` only works while blurred (nothing says `/help` also works while typing), mouse wheel and Stop/queue clicks, `^c` behaviour. Wrong or unreachable: "Alt/Shift+Enter" (see 7), `Tab` listed under "Not typing" but acts while typing too, undocumented Left/Right turn stepping (`app.rs:913`). The card is 24+ rows and is clipped, not scrolled, below that (`draw_help`, `h = (len + 3).min(area.height)`). The focused footers never mention Esc, `?` or `/help` (`ui/mod.rs:492-522` shows `? help` only when blurred and 66+ columns wide).
- **User experiences:** The one place users learn keys is inaccurate, and a fresh user in a focused box (the default on launch) is never told how to find it.
- **Fix:** Update the card to match the code, make it scroll or paginate on short terminals, and add `Esc leave · /help` to the focused footer.

### 16. Wheel moves a fixed 3 rows per event; trackpad flings fly, no easing
- **Evidence:** `app.rs:30` (`WHEEL_ROWS = 3`), `app.rs:1107-1127`; each event redraws at once (`main.rs:700-704`).
- **User experiences:** A trackpad sends dozens of events per swipe, so 3 rows each races through the text; a mouse notch jumps three lines with no easing. This is the "not smooth like Claude/Gemini" feel, independent of the transcript redesign.
- **Fix:** Move 1 row for events that arrive in a burst (under about 40 ms apart) and 3 for isolated notches; optionally ease large jumps over two or three frames. Skip the arrow-key behaviour when `--no-mouse` (many terminals turn the wheel into Up/Down in the alternate screen, which here means history recall *(code-read, not verified)*).

### 17. Idle redraw cost
- **Evidence:** Measured with the release binary in a pty at 140x40: `--screen idle` about 0.2 s CPU per 8 s (about 2.5%) and about 400 KB/s of terminal output; `--screen thinking` about 0.5 s CPU per 8 s (about 6.5%) and about 1 MB/s; `--static` 0 CPU and 0 bytes. Animation runs at 30 fps calm and 60 fps with motion (`app.rs:83-85`).
- **User experiences:** Fine on a local terminal, but 0.4 to 1 MB/s is a lot over SSH or inside a multiplexer, and is the likeliest source of flicker and input lag there. Typing stays responsive locally (input is read on its own thread and triggers an immediate redraw).
- **Fix:** Reduce the brain to about 15 fps when idle and unfocused, or when no key was pressed for 10 s; stop animating when the terminal reports focus lost (enable `EnableFocusChange`). Offer `--static` as the SSH recommendation in the README.

### 18. Small terminals: multi-line drafts invisible; queue and Stop gone
- **Evidence:** `ui/mod.rs:571-580` (`box_extra` needs `screen.height >= 18`) and `ui/strip.rs:14` (`MIN_SCREEN_H = 14`). Probe at 60x14: after "line one" Alt+Enter "line two" the box shows only "line two"; at 40x12 there is no Stop button or queue.
- **User experiences:** In a short split pane they cannot see what they wrote above the cursor line, and cannot see or click Stop (Esc Esc still works).
- **Fix:** Below 18 rows show "(2 lines)" in the box border; below 14 rows put "working · Esc Esc stops" in the footer line.

### 19. Queue strip does not say how to remove or steer; Stop is one unconfirmed click
- **Evidence:** `ui/strip.rs:55-57`: with a running turn the header reads "working · Esc Esc stops" and queued rows below it carry no "queued" label or `^x` hint; the "queued" notice lasts 4 s (`composer.rs:20`). `app.rs:1172-1175`: a click on Stop interrupts immediately; Stop sits one row above the input.
- **User experiences:** A queued message looks like part of the working status. Removal is `^x`/`x` or clicking a 3-cell ✕, none of it shown. A mis-click on Stop cancels both halves.
- **Fix:** Label rows "queued 1/2" and add "^x remove" to the header; make Stop require a second click within 3 s, or style it as "Stop (Esc Esc)" with a short confirm state.

### 20. Send timeout can mean "delivered but reported failed"; concurrent sends are unordered
- **Evidence:** `chat.rs:15` (`SEND_TIMEOUT` 10 s, kills `hc send`) and `chat.rs:112-148`; `main.rs:492-511` spawns a new thread per message with no ordering.
- **User experiences:** On a slow `hc`, the message may land after "send timed out" shows, and a retry duplicates it. Two fast messages (or `/clear` to both halves) can arrive in either order. There is no "sending..." state.
- **Fix:** Send from one ordered worker queue; on timeout say "may have been delivered, check the pane" instead of a plain failure; mark the turn "sending" until `hc` returns.

### 21. Answering placeholder and footer advertise Tab when there is nothing to expand
- **Evidence:** `ui/answering.rs:169` ("Follow up or press Tab to inspect where we split...") appears even when the answer shows "Opus & Neon agreed". Probe: Tab with no disagreements sets `expanded = true` and changes nothing on screen.
- **Fix:** Use "Follow up..." when `disagreements` is empty; ignore Tab then.

### 22. Left/Right on an empty box step turns; chip and pill are not clickable (covered by v0.4.0)
- **Evidence:** `app.rs:913-914` (Left/Right with an empty box call `step_turn`, undocumented), `app.rs:1131-1200` has no hit test for the disagreement chip or the "↓ new answer" pill (`ui/extras.rs:50-66`); the scrollbar is not clickable or draggable either.
- **User experiences:** A habitual Left/Right on an empty box changes the transcript turn. The chip and the pill look like buttons but do nothing; only the scrollbar click is not in the v0.4.0 spec.
- **Fix:** Covered by v0.4.0 items 1, 2, 3 and 6. Additionally make the scrollbar track click-to-jump and drag.

---

## What works well (keep)
- Approvals: Esc-then-key design, per-prompt focus, risky second press, and clear hint text; plain a/d/p never act while the box is focused.
- Bracketed paste never sends; slash commands never broadcast an unknown command; the queue clears with a notice when a half goes offline.
- `--static` is genuinely idle (0 CPU, 0 bytes); no panics at 0x0, 20x5, 40x12.
- Notices on the box border do not move the layout; errors persist until the user types.
