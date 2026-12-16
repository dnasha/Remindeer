# Remindeer spec (v1.1)

A quiet Windows utility that helps you remember, start and choose. No AI, account or cloud.
All numbers here are starting values to tune through use.

**Principles**
1. Capture takes seconds. Every field except the title is optional.
2. Show a few good choices, never the whole pile.
3. Closing a nudge is not answering it, and answering is always easy.
4. Friction grows with avoidance, and is always useful friction.
5. Never block the screen or steal focus.

## 1. Core loop
Capture (global hotkey) → nudge at a good moment → choose or respond → quiet while working → check in.

## 2. Task input
| Field | Quantitative | Qualitative | Default |
|---|---|---|---|
| When | date, time, "in 2h" | now, today, tomorrow, this week, soon, someday | soon |
| Kind | **at** (happens then) or **by** (finish before then) | | a bare clock time is at, a bare day is by |
| How long | `20m`, `2h` | | from difficulty: 5m, 15m, 30m, 1h, 2h |
| Difficulty | 1-5 slider | trivial ... brutal | 3 |
| Motivation | 1-5 slider, stored 5-1 | keen ... dreading, so both sliders get worse to the right | 3 |
| Must do | `!` toggle | | off |
| Why | | free text, quoted back when you stall | none |

Importance is derived, not asked: time pressure + must-do + time waiting. Difficulty and motivation
decide *how* a task is offered (warm-up or small step), so dreading a task never makes it less important.

Typed shortcuts fill the same fields as the controls, with a live preview:
`dentist at tue 2pm` · `email sam now easy` · `taxes this week hard dread !`

Fuzzy times keep the words you used, plus a resolved window:
- **now**: nudge immediately (even during focus, or up to an hour outside hours), top pressure until started
- **today**: end of active hours (tomorrow's, if already past)
- **this week**: end of Sunday, and the preview shows that date
- **soon**: no deadline, pressure climbs with age to a medium ceiling
- **someday**: no deadline, climbs slowly to a low ceiling

## 3. Choosing what to show
**At** tasks are alarms with lead time, outside the ranking. The rest compete for three slots:

1. **Pressing**: the most time-critical task, otherwise the highest pressure.
2. **Quick win**: 15 minutes or less, favoring easy, wanted and not recently shown.
3. **Chip away**: hard or dreaded, favoring pressure and longest unseen. Offered as a 10-25 minute step.

Rules:
- **Order:** if something is critical it goes first. Otherwise easiest first, as a warm-up.
- **Critical** accounts for pile-ups: walk deadlines in order, adding up the work. If any point has
  under 4 working hours of spare time, everything before it is critical. Assume half of active hours
  are workable.
- **Several critical:** a second takes a slot, except on every fourth screen, so other work still surfaces.
- **Upcoming event:** only offer tasks or steps that fit before it.
- **Overdue or impossible:** leave the critical calculation and ask to move, shrink or drop. Impossible
  means longer than the active time left, or the wall time when under 4 hours remain.
- **Overload:** when the work cannot fit, say so and offer triage.
- **Explainable:** each option says why it is there ("due in 4h", "5 min win", "waiting 6 days").

Example at 1pm:

    > Send report           due 5pm, about 1h
      Reply to Sam          5 min win
      Taxes: find the W-2   10 min step, waiting 6 days

## 4. Nudge timing
- **Good moments:** unlock, return from idle, leaving fullscreen, finishing a task.
- **Hold during:** fullscreen, presenting, Do Not Disturb, away, outside active hours (check-ins too,
  unless for an event).
- **Exact-time and must-do** tasks can still show a whisper during fullscreen.
- **Budget for flexible tasks:** one nudge on screen at a time, at least 45 minutes apart.
  The gap widens when nothing is pressing and narrows to 15 minutes when critical.
- **Retries:** an ignored card waits that same gap. Ignored alarms retry after 2, 5, 10, 30, then 60 minutes.
- **Alarm strips:** one at a time. It gives way only to an alarm that hasn't yet had a strip.
- **After finishing:** the next offer waits 15 minutes.
- **After capture:** flexible nudges wait 5 minutes.
- **Snoozes:** end when promised, but never later than the last active moment that leaves time to finish.
- **After "Doing it":** silent for the estimate (25 minutes maximum per step), then check in.

## 5. Progressive friction
Ignoring and deferring are different problems.

| Ignored | Response |
|---|---|
| first | tray icon changes, small card in a corner |
| again | returns at the next natural break, near the active window |
| repeatedly | slim strip on a screen edge until answered, never over the center |

| Deferred | Response |
|---|---|
| 1st | one-click snooze |
| 2nd | pick when |
| 3rd+ | pick what's wrong, and get the matching fix |

Fixes: too big → first step · don't want to → show the why, try 5 minutes · bad time → reschedule ·
blocked → wait until a date · doesn't matter → drop, without guilt.

Any open must-do raises the card one level. Someday never passes the first level.

## 6. Look and mascot
Plain, small, keyboard-first. Follows Windows' light/dark mode unless one is chosen. Any accent, shifted
to 4.5:1 against the window. The deer is punctuation: tray icon, empty state, finishing something
dreaded, third deferral, all clear, a new rank, a streak. It can be turned off.

**Reward without more nagging.** None of this adds a nudge.
- Points follow effort (difficulty, +2 dreaded or meh, +1 must-do), so easy wins can't outrun hard work.
- Seven ranks, shown as growing antlers. They never go down except by undoing a finish.
- Streaks count active days, so 1am belongs to the night before when hours run that late.
- Cheers follow something you just did: rank > all clear > dreaded > streak, one at a time.
- Quotes rotate through every one before repeating and hold still while a card is up. Public domain,
  each checked against the source text. Your own "why" takes precedence over a quote.

**Time is finite.** Stats counts active hours rather than 24-hour days: today's ring, week, month and
year meters, what's left of the year, the cost of an hour put off daily, and a tile for every day of
the year so that what's spent and what's left are seen together.

## 7. Technical
- Rust with `windows-sys` (from windows-rs): Win32 and GDI. No webview or async runtime.
  GDI replaced the planned Direct2D, which loads the GPU driver and with it far more memory.
- `core` crate (model, parser, picker, nudge state machine) is pure and takes the clock as input.
  `app` crate holds Windows integration and UI.
- One process, event-driven timers, UI created on demand.
- Targets: under 5 MB private memory hidden, about 0% idle CPU, single exe under 3 MB.
- Shareable: 64-bit Windows 10 22H2/11, static CRT, no admin or installer, per-monitor DPI,
  locale-aware dates, configurable hotkey and hours, no hardcoded paths.
- Data: versioned JSON in `%APPDATA%\Remindeer`, atomic saves with one backup.
- An unsigned exe will show a SmartScreen warning when shared.

## 8. Build order
1. `core` with tests and a simulated week
2. Tray, hotkey capture, storage (check the memory target here)
3. Choice card and timed alarms
4. Timing and progressive friction
5. Settings, mascot, polish

Out of scope: sync, mobile, calendar import, categories, recurring tasks.

## 9. Evidence so far
A rough Python simulation (80 runs of 40 days per case, synthetic users who refuse hard tasks more often)
compared the slots with a plain top-three weighted score.

| Workload, willingness | Late: plain | Late: slots | Hard unseen >3 days: plain | Hard unseen >3 days: slots |
|---|--:|--:|--:|--:|
| light, willing | 0.9% | 0.8% | 0% | 0% |
| light, reluctant | 2.9% | 3.5% | 8% | 0% |
| busy, willing | 0.9% | 1.0% | 11% | 0% |
| busy, reluctant | 8.5% | 9.2% | 54% | 27% |
| overloaded, willing | 2.7% | 2.6% | 48% | 24% |
| overloaded, reluctant | 16.6% | 14.8% | 71% | 69% |

- Slots keep hard work visible at little or no cost to deadlines.
- A 2-hour critical buffer was later than 4 hours in every case, hence 4.
- No picker rescues an overloaded, reluctant user, hence triage.
- Not tested there: events, nudge timing, friction, or real human behavior.

The Rust simulation (`cargo test --release -- --ignored --nocapture`, 200 seeded weeks per case) counts
nudges per day:

| Responds to | Tasks added per day | Nudges per day |
|--:|--:|--:|
| 100% | 3 | 7.0 |
| 100% | 8 | 18.5 |
| 60% | 5 | 17.6 |
| 30% | 5 | 25.0 |
| 0% (a strip stands) | 4 | 7.2 |

## 10. Decisions
1. No recurring tasks.
2. Active hours 9am-10pm. Hotkey Ctrl+Alt+R: the proposed Ctrl+Alt+Space was already taken on the
   development PC.
3. An optional soft sound for must-do alarms, off by default.
