# Remindeer

A quiet Windows task nudger. It lives in the tray, offers up to three sensible choices at good
moments, and gets gradually harder to ignore without ever blocking the screen.

## Try your first reminder

Press **Ctrl+Alt+R**, type `send invoice by fri 5pm 20m`, and check the preview
before pressing Enter. Click the deer in the tray when you have time to work.
For a reminder at a particular moment, try `stretch in 20 min`.

Remindeer runs locally without an account. Task titles, notes and history are
saved as readable JSON. Keep the [data folder](#data) private when sharing logs
or reporting a bug.

## Build and run

On Windows x64, install [Rust](https://rustup.rs/) with the stable MSVC toolchain,
Visual Studio C++ Build Tools and the Windows SDK. From the repository root run

```powershell
cargo build --release --locked
.\target\release\remindeer.exe
```

The app is the single file `target\release\remindeer.exe`. It needs no installer, admin rights or
runtime. Copy it somewhere permanent before turning on **Start with Windows**, which records its path.

## Use

| To | Do |
|---|---|
| Add a task | **Ctrl+Alt+R**, type, Enter |
| Ask "what now?" | click the tray icon, or Enter on an empty capture box |
| See every task, stats, change settings, quit | right-click the tray icon |
| See the time you have left and what you've done | **Stats**, in the tray menu or the task list |
| Pick from a focused card | 1-3 or the arrow keys, then Enter |
| Close or go back | Esc |

Closing a nudge doesn't answer it: it comes back, a little more visible. Buttons on a card that has
just appeared or changed ignore clicks for half a second, so a double-click can't answer the next one.

### What you can type

| | Examples |
|---|---|
| Happens at | `dentist at tue 2pm`, `standup 9:30am`, `stretch in 20 min` |
| Finish by | `report by fri 5pm`, `form due dec 24`, `pay rent tomorrow` |
| Fuzzy | `now`, `today`, `this week`, `next week`, `soon`, `someday` |
| How long | `20m`, `2h`, `1h30`, `for 45 mins` |
| Difficulty | `trivial`, `easy`, `medium`, `hard`, `brutal` |
| Motivation | `keen`, `willing`, `meh`, `dread` |
| Must do | a separate `!` |
| Why | `... because the refund pays for the trip` |

Shortcuts are read from the end of the line. Clear times such as `at 3pm` work anywhere. The preview
shows what was understood, and "double quotes" keep a title literal.

A time alone means *happens at*. Use `by` for a deadline.

Words that often belong to a title are only read as shortcuts when it's clear:

- `easy`, `medium`, `hard`, `willing`, `keen` and `excited` need another shortcut next to them, or a
  `~` in front. "work hard" is a title; `essay ~hard` and `essay friday hard` are hard tasks.
- A capitalized `Now`, `Hard` and the like stays in the title.
- There are no repeating tasks, so "every monday 9am" asks you for a one-off time before saving.

## Stats and rewards

- **Time left:** today's active hours, this week, month and year, and the days, weeks, months and
  weekends left in the year.
- **Every day of the year:** a tile for each day. Darker means more done; hollow is still to spend.
  Point at a tile, bar, ring or meter for its details.
- **Antlers:** finishing earns points equal to the difficulty, plus 2 if you dreaded it (or felt meh)
  and 1 for a must-do. Ranks are Fawn, Button buck (25), Spike (75), Forkhorn (175), Buck (350),
  Royal (700) and Monarch (1500). Dropping earns nothing, and restoring takes the points back.
- **Streak:** days in a row with something done. Today doesn't break it until it's over.
- **Cheers:** for a new rank, all clear, a hard or dreaded task, and a streak's first task of the day.
  They are part of the deer mascot, so turning it off turns them off.

## Appearance

Settings has System, Dark and Light themes, eight accents, and a box for any `#RRGGBB`. The shade is
adjusted as far as it takes to stay readable. Windows high contrast always wins.

Quotes about time show on cards, the empty task list and Stats, never on strips or fullscreen pills.
Turn them off in Settings. Their sources are listed in `crates/core/src/quotes.rs`.

## When it stays quiet

- **Do Not Disturb, presenting, locked or away:** nothing pops up, and the tray icon gets a red dot.
- **Fullscreen:** only alarms and must-do tasks show, as a small pill without the task's title.
- **Outside active hours:** only alarms, check-ins for timed events, and "now" tasks.
- **Just after you add a task:** nothing for five minutes, except alarms and "now".

## Data

`%APPDATA%\Remindeer\tasks.json`, with the previous save in `tasks.bak.json`. The Finished list keeps
the last 50 tasks. Daily totals remain in Stats. Quit before editing by
hand. Set `REMINDEER_DATA_DIR` to keep data elsewhere.

## Code

- `crates/core`: model, parser, picker, nudge engine, actions, stats and quotes. Time is an input, so tests can simulate a day without waiting.
- `crates/app`: Win32 tray, windows, sensing and storage. `views/` are pure descriptions of windows.

```powershell
cargo test --release
```

The design and its tuning numbers are in [SPEC.md](SPEC.md).

## Known limits

- Reading Do Not Disturb uses an undocumented Windows API. If an update breaks it, nudges will
  show during Do Not Disturb, and a unit test will fail.
- Times are wall-clock times. Intervals spanning a daylight-saving change are off by an hour.
- English shortcuts only, although date order and 24-hour display follow your locale.
- The exe is unsigned, so other people will see a SmartScreen warning.

## Development and license

Remindeer was co-developed with AI assistance from Claude Opus 5.5 and GPT 6.3 Astra.

The project source is licensed under the [GNU General Public License v3.0 only](LICENSE) (GPL-3.0-only).
