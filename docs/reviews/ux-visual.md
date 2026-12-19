# Big Brain TUI — Visual UI/UX Audit

- **Date:** 2026-12-19
- **Target:** `main` (`2d5d74b`)
- **Method:** Multimodal vision inspection of 13 rendered states across `140x40`, `100x30`, `80x24`, and `40x12`
- **Comparison baseline:** Claude Code and `agy 1.5.32`
- **Ownership split:** Neon = transcript/scroll + brain/axons + visual/layout/chips; Opus = input/keys/menus/notices/approvals

---

## Summary

| # | Severity | Finding | Owner |
|---|----------|---------|-------|
| 1 | Important | Queue strip and approval bar draw over axon tips and helper labels | Neon |
| 2 | Important | At `100x30` with 4 running limbs + queue strip, 3 of 4 limbs disappear with no `+N` overflow indicator | Neon |
| 3 | Important | Working/thinking state keeps Idle placeholder and `enter send` footer | Opus |
| 4 | Important | Slash menu (`/`) is narrower than the prompt box, unbordered, and hides overflow commands with no scroll/count hint | Opus |
| 5 | Important | `@` file picker gives zero visual feedback while indexing or when 0 files match | Opus |
| 6 | Important | `[Image #1]` attachment chips render as plain text indistinguishable from hand-typed text | Neon |
| 7 | Important | Help overlay (`?`) omits `^v` image paste / drag-drop, shows stale paging wording, and leaks demo-only keys in live mode | Opus |
| 8 | Important | Approval bar action buttons lack color contrast, and narrow `80x24` wing truncates command to 1 letter (`r...`) | Opus |
| 9 | Important | Tiny pane (`40x12`) footer clips mid-word (`^b focus co`) | Neon |
| 10 | Nit | Redundant persistent `queued` top-border badge while queue strip is already visible | Opus |
| 11 | Nit | Peek overlay (`^p`) tab clarity & 1-row chat border bleed | Neon |
| 12 | Nit | Single-turn paging & 1-line prompt clipping (`main` `2d5d74b`) — *already fixed in `neon/continuous-transcript`* | Neon |

---

## Important Findings

### 1. Queue strip and approval bar draw over axon tips and helper labels

- **Severity:** Important
- **Location:** `tui/src/ui/mod.rs:583-605`, `tui/src/ui/mod.rs:648-659`, `tui/src/ui/answering.rs:159`
- **What the user sees:** In `140x40` thinking + 4 limbs + queue, and in `140x40` thinking + approval bar, the docked queue strip and approval bar paint directly on top of the brain's lower axons and helper labels. Left/right labels get sliced mid-word (`sonnet-5.5 · trace token refre`, `gout cache invalidation (8.0s)`) and the middle 2 running limbs are buried completely. (`answering.rs:159` subtracts `dock_rows`, but the brain/axons layout does not.)
- **Proposed fix:** Subtract `dock_rows` + approval bar height from the brain/axons layout rect before rendering the brain and axons so limbs always sit cleanly above overlays.
- **Suggested owner:** Neon

### 2. At `100x30` with 4 running limbs + queue strip, 3 of 4 limbs disappear with no `+N` overflow indicator

- **Severity:** Important
- **Location:** `tui/src/brain/axons.rs:538-568`, `tui/src/brain/axons.rs:752-754`
- **What the user sees:** Only 1 limb shows above the queue strip and the other 3 running limbs vanish silently with no `+N` overflow indicator.
- **Proposed fix:** Render as many stacked rows as fit in `avail_below`, and replace/append a `+N more` pill on the last visible row whenever `shown > fit_rows`.
- **Suggested owner:** Neon

### 3. Working/thinking state keeps Idle placeholder and `enter send` footer

- **Severity:** Important
- **Location:** `tui/src/ui/idle.rs:104`, `tui/src/ui/idle.rs:113`, `tui/src/ui/answering.rs:180`, `tui/src/ui/answering.rs:1628`, `tui/src/ui/thinking.rs:158`
- **What the user sees:** Even while `working · Esc Esc stops` and 2 items are queued, the prompt box shows `"Ask Big Brain anything... (/ commands, @ files)"` and the footer shows `"enter send"` instead of `"enter queue · Alt+Enter steer"`.
- **Proposed fix:** Switch the placeholder to `"Queue a follow-up… (Alt+Enter steers)"` and the footer to `"enter queue · Alt+Enter steer · Esc Esc stop · ^p peek"` whenever either half is working.
- **Suggested owner:** Opus

### 4. Slash menu (`/`) is narrower than the prompt box, unbordered, and hides overflow commands with no scroll/count hint

- **Severity:** Important
- **Location:** `tui/src/ui/strip.rs:133-180` (`draw_popup`, width clamped at `box_rect.width.min(64)` on line 141, `rows` capped at `POPUP_ROWS` on line 140)
- **What the user sees:** The `/` popup renders narrower than the prompt box, has no border/frame, and shows only 6 rows (`/help`..`/model`), hiding `/usage`, `/opus`, and `/neon` with zero `↓ N more` indicator and no `↑/↓ · enter/tab · esc` navigation hint (unlike Claude Code and `agy`).
- **Proposed fix:** Align popup width to `prompt_box`, add a subtle frame/top divider, show `↓ N more` when truncated, and add a compact 1-line nav hint.
- **Suggested owner:** Opus

### 5. `@` file picker gives zero visual feedback while indexing or when 0 files match

- **Severity:** Important
- **Location:** `tui/src/ui/strip.rs:135-139` (early return when `p.items.is_empty()`)
- **What the user sees:** Typing `@tui/` before indexing completes or with 0 matching files renders nothing at all, which looks broken compared to `agy` and Claude Code.
- **Proposed fix:** Render a 1-row status popup (`"Indexing files…"` while warming up; `"No matching files"` on empty match) matching the `/` popup frame.
- **Suggested owner:** Opus

### 6. `[Image #1]` attachment chips render as plain text indistinguishable from hand-typed text

- **Severity:** Important
- **Location:** `tui/src/ui/mod.rs:665-722` (prompt box text rendering ignores `input.chips()`), `tui/src/ui/answering.rs:225-227` (reference chip pill style in transcript)
- **What the user sees:** Real `[Image #1]` attachment chips inside the prompt box have no background pill or accent color, making them indistinguishable from hand-typed `[Image #1]`.
- **Proposed fix:** Style `ChipSpan` ranges in `prompt_box` with a tinted pill background + accent foreground so real attachments pop visually while hand-typed `[Image #1]` stays plain.
- **Suggested owner:** Neon

### 7. Help overlay (`?`) omits `^v` image paste / drag-drop, shows stale paging wording, and leaks demo-only keys in live mode

- **Severity:** Important
- **Location:** `tui/src/ui/extras.rs:72-120` (missing `^v`/drag-drop; stale `"scroll the answer, then earlier turns"` at line 95; demo-only `("1 2 3, Space", "screens, pause")` at line 101)
- **What the user sees:** The `?` help card omits `^v` image paste and drag-drop, still uses stale paging wording, and lists demo-only `1 2 3, Space` even in live `--watch` mode.
- **Proposed fix:** Add `^v` + drag-drop, update the scroll description, hide demo-only `1 2 3, Space` when live (`app.chat.is_some()`), and keep modal padding clear of the bottom prompt border at `80x24` and `100x30`.
- **Suggested owner:** Opus

### 8. Approval bar action buttons lack color contrast, and narrow `80x24` wing truncates command to 1 letter (`r...`)

- **Severity:** Important
- **Location:** `tui/src/ui/approval_bar.rs:109-114`, `tui/src/ui/approval_bar.rs:143-155`, `tui/src/ui/approval_bar.rs:198`
- **What the user sees:** `[ Approve ]-[ Deny ]-[ Peek ]` sit as plain white brackets inline with the yellow border with low button contrast (unlike the golden `Stop` pill). On `80x24`, the wing shows `● Opus · needs approval: r...` — a useless 1-letter truncation duplicating the approval bar.
- **Proposed fix:** Style Approve (mint/green pill), Deny (coral/red pill), and Peek (muted pill) with real button contrast matching the golden `Stop` pill, and drop the truncated command suffix from the wing when the approval bar is visible.
- **Suggested owner:** Opus

### 9. Tiny pane (`40x12`) footer clips mid-word (`^b focus co`)

- **Severity:** Important
- **Location:** `tui/src/ui/idle.rs:113`, `tui/src/ui/answering.rs:180`
- **What the user sees:** At `40x12`, the footer clips right in the middle of a word (`^b focus co`) instead of dropping whole `·`-separated segments cleanly.
- **Proposed fix:** Drop trailing `·`-delimited segments that do not fit `area.width` instead of hard-clipping mid-word.
- **Suggested owner:** Neon

---

## Nits

### 10. Redundant persistent `queued` top-border badge while queue strip is already visible

- **Severity:** Nit
- **Location:** `tui/src/app.rs:1336` (`self.cx.set_notice("queued", now_ms)`), `tui/src/ui/mod.rs:733-752`
- **What the user sees:** A persistent `"queued"` label sits on the prompt box top border while the queue strip directly above already shows the numbered queued items.
- **Proposed fix:** Skip the border `"queued"` note when the queue strip is visible (or auto-clear after 1.5s).
- **Suggested owner:** Opus

### 11. Peek overlay (`^p`) tab clarity & 1-row chat border bleed

- **Severity:** Nit
- **Location:** `tui/src/ui/peek.rs:41-88` (header comment & draw at line 87-88, modal layout at lines 42-69)
- **What the user sees:** The inactive `[2] Neon` tab lacks a status dot and `(t1)` is raw terminal jargon; at `100x30` the chat box border peeks 1 row below the modal.
- **Proposed fix:** Show live status dots in both tabs (`[1] ● Opus  [2] ● Neon`) and center/pad the modal cleanly.
- **Suggested owner:** Neon

### 12. Single-turn paging & 1-line prompt clipping (`main` `2d5d74b`)

- **Severity:** Nit
- **Location:** `main` (`2d5d74b`) — **already fixed in Neon's in-flight v0.4.0 branch (`neon/continuous-transcript`)**
- **What the user sees:** Recorded here for completeness only so the merged ranked list does not duplicate work already in flight on `neon/continuous-transcript`.
- **Proposed fix:** None needed on `main`; lands with `neon/continuous-transcript`.
- **Suggested owner:** Neon
